//! スクリプトカーブのLuaの実行環境。
//!
//! 元のプラグインは評価のたびにLuaの状態を作り直していた。
//! ここではスレッドごとに状態を使い回し、評価のたびにグローバル変数を初期状態へ戻すことで、
//! 評価の間で値が残らない動作を保ったまま高速化している。
//! スクリプトが`getcurve()`で別のスクリプトを呼ぶ場合は、入れ子の深さごとに別の状態を使う。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use mlua::{Function, Lua, LuaOptions, StdLib, Value, Variadic};

use super::modifier::NoiseSettings;
use super::types::EditMode;

/// `getcurve()`の入れ子の上限。
const MAX_DEPTH: usize = 64;
/// 1つの状態に保持する、コンパイル済みスクリプトの数の上限。
const MAX_CACHED_CHUNKS: usize = 64;

/// `getcurve()`で参照するカーブの提供元。
pub trait CurveSource {
    /// カーブの値。モードとパラメータの組に対応するカーブがなければ`None`。
    fn curve_value(
        &self,
        mode: EditMode,
        param: i32,
        progress: f64,
        start: f64,
        end: f64,
    ) -> Option<f64>;
}

struct Runtime {
    lua: Lua,
    run: Function,
    /// グローバル変数を初期状態へ戻す関数。
    reset: Function,
    chunks: HashMap<String, Function>,
}

/// 実行用の関数`run(f, noise, getcurve, t, st, ed)`と、後始末用の関数`reset()`を返す。
const RUNNER: &str = r"
local g, m = _G, math
local next, rawset, rawget, setfenv = next, rawset, rawget, setfenv
local getmetatable, setmetatable = getmetatable, setmetatable
local function snapshot(target)
    local copy = {}
    for k, v in next, target do copy[k] = v end
    return copy
end
local globals, maths = snapshot(g), snapshot(m)
local function restore(target, original)
    if getmetatable(target) ~= nil then setmetatable(target, nil) end
    for k in next, target do
        if original[k] == nil then rawset(target, k, nil) end
    end
    for k, v in next, original do
        if rawget(target, k) ~= v then rawset(target, k, v) end
    end
end
local function run(f, noise, getcurve, t, st, ed)
    setfenv(f, g)
    g.noise, g.getcurve, g.t, g.st, g.ed = noise, getcurve, t, st, ed
    return (f())
end
local function reset()
    restore(g, globals)
    restore(m, maths)
end
return run, reset
";

impl Runtime {
    fn new() -> mlua::Result<Self> {
        let lua = Lua::new_with(StdLib::MATH, LuaOptions::default())?;
        let (run, reset) = lua.load(RUNNER).call(())?;
        Ok(Self {
            lua,
            run,
            reset,
            chunks: HashMap::new(),
        })
    }

    fn chunk(&mut self, script: &str) -> mlua::Result<Function> {
        if let Some(chunk) = self.chunks.get(script) {
            return Ok(chunk.clone());
        }
        let chunk = self
            .lua
            .load(script)
            .set_mode(mlua::chunk::ChunkMode::Text)
            .into_function()?;
        if self.chunks.len() >= MAX_CACHED_CHUNKS {
            self.chunks.clear();
        }
        self.chunks.insert(script.to_owned(), chunk.clone());
        Ok(chunk)
    }

    fn evaluate(
        &mut self,
        script: &str,
        curves: &dyn CurveSource,
        t: f64,
        st: f64,
        ed: f64,
    ) -> mlua::Result<f64> {
        let chunk = self.chunk(script)?;
        self.lua.scope(|scope| {
            let noise = scope.create_function(|_, args: Variadic<Value>| noise(t, &args))?;
            let getcurve = scope.create_function(|_, args: Variadic<Value>| {
                get_curve(curves, (t, st, ed), &args)
            })?;
            let result: Value = self.run.call((chunk, noise, getcurve, t, st, ed))?;
            // 数値に変換できない戻り値は0として扱う
            Ok(self.lua.coerce_number(result)?.unwrap_or(0.))
        })
    }
}

thread_local! {
    /// 使っていない実行環境。入れ子の評価では、ここから別のものを取り出す。
    static IDLE: RefCell<Vec<Runtime>> = const { RefCell::new(Vec::new()) };
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// スクリプトを評価する。エラーの場合は`None`を返す。
pub fn evaluate(script: &str, curves: &dyn CurveSource, t: f64, st: f64, ed: f64) -> Option<f64> {
    let depth = DEPTH.get();
    if depth >= MAX_DEPTH {
        return None;
    }
    let mut runtime = match IDLE.with_borrow_mut(Vec::pop) {
        Some(runtime) => runtime,
        None => Runtime::new()
            .inspect_err(|error| log::error!("failed to initialize Lua: {error}"))
            .ok()?,
    };
    DEPTH.set(depth + 1);
    let result = runtime.evaluate(script, curves, t, st, ed);
    DEPTH.set(depth);
    // 初期状態へ戻せなくなった実行環境は捨てる
    if runtime.reset.call::<()>(()).is_ok() {
        IDLE.with_borrow_mut(|idle| idle.push(runtime));
    }
    result
        .inspect_err(|error| log::debug!("script error: {error}"))
        .ok()
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number),
        Value::Integer(number) => Some(*number as f64),
        _ => None,
    }
}

fn no_matching_arguments(function: &str) -> mlua::Error {
    mlua::Error::runtime(format!("{function}: no matching function call"))
}

/// `noise([amp[, freq[, phase[, octaves[, seed]]]]])`
fn noise(t: f64, args: &[Value]) -> mlua::Result<f64> {
    let args: Vec<f64> = args
        .iter()
        .map(number)
        .collect::<Option<_>>()
        .filter(|args: &Vec<f64>| args.len() <= 5)
        .ok_or_else(|| no_matching_arguments("noise"))?;
    let arg = |index: usize, default: f64| args.get(index).copied().unwrap_or(default);
    let settings = NoiseSettings {
        frequency: arg(1, 1.) as f32,
        octaves: arg(3, 1.) as i32,
        seed: arg(4, 0.) as i32,
    };
    Ok(arg(0, 1.) * settings.sample(t - arg(2, 0.)))
}

/// `getcurve(mode, param[, t[, st, ed]])`
fn get_curve(
    curves: &dyn CurveSource,
    (t, st, ed): (f64, f64, f64),
    args: &[Value],
) -> mlua::Result<Option<f64>> {
    let error = || no_matching_arguments("getcurve");
    let (mode, rest) = args.split_first().ok_or_else(error)?;
    let rest: Vec<f64> = rest
        .iter()
        .map(number)
        .collect::<Option<_>>()
        .ok_or_else(error)?;
    let (param, t, st, ed) = match rest[..] {
        [param] => (param, t, st, ed),
        [param, t] => (param, t, st, ed),
        [param, t, st, ed] => (param, t, st, ed),
        _ => return Err(error()),
    };
    let mode = match mode {
        Value::String(name) => EditMode::from_name(&name.to_string_lossy()),
        // 番号で指定する場合は、すべての引数が必要
        mode if rest.len() == 4 => {
            EditMode::from_script_number(number(mode).ok_or_else(error)? as i32)
        }
        _ => return Err(error()),
    };
    Ok(mode.and_then(|mode| curves.curve_value(mode, param as i32, t, st, ed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 番号1が`t`の2乗を返し、番号2が自分自身を呼び続ける提供元。
    struct TestCurves;

    impl CurveSource for TestCurves {
        fn curve_value(&self, mode: EditMode, param: i32, t: f64, st: f64, ed: f64) -> Option<f64> {
            assert_eq!(mode, EditMode::Script);
            match param {
                1 => evaluate("return st + (ed - st) * t * t", self, t, st, ed),
                2 => evaluate("return getcurve('script', 2) or 7", self, t, st, ed),
                _ => None,
            }
        }
    }

    fn eval(script: &str) -> Option<f64> {
        evaluate(script, &TestCurves, 0.5, 10., 20.)
    }

    #[test]
    fn evaluates_with_the_variables() {
        assert_eq!(eval("return (ed - st) * t + st"), Some(15.));
        assert_eq!(eval("return math.max(t, st, ed)"), Some(20.));
    }

    #[test]
    fn errors_return_none() {
        assert_eq!(eval("return ("), None);
        assert_eq!(eval("return nothing.field"), None);
        assert_eq!(eval("error('x')"), None);
        // 文字列や入出力のライブラリは使えない
        assert_eq!(eval("return string.len('a')"), None);
        assert_eq!(eval("return os.time()"), None);
        assert_eq!(eval("return t"), Some(0.5));
    }

    #[test]
    fn non_numbers_become_zero() {
        assert_eq!(eval("return nil"), Some(0.));
        assert_eq!(eval("return {}"), Some(0.));
        assert_eq!(eval(""), Some(0.));
        assert_eq!(eval("return '12'"), Some(12.));
    }

    #[test]
    fn globals_do_not_survive_evaluations() {
        assert_eq!(eval("x = (x or 0) + 1; return x"), Some(1.));
        assert_eq!(eval("x = (x or 0) + 1; return x"), Some(1.));
        assert_eq!(eval("math.floor = nil; math.extra = 1; return 1"), Some(1.));
        assert_eq!(eval("return math.extra and 5 or math.floor(1.5)"), Some(1.));
        assert_eq!(eval("setfenv(1, {}); return 3"), Some(3.));
        assert_eq!(eval("setfenv(1, {}); return 3"), Some(3.));
        assert_eq!(
            eval("setmetatable(_G, { __index = function() return 9 end }); return y"),
            Some(9.)
        );
        assert_eq!(eval("return y and 1 or 2"), Some(2.));
        // 解除できないメタテーブルが設定されても、次の評価に影響しない
        eval("setmetatable(_G, { __metatable = 1, __index = function() return 9 end })");
        assert_eq!(eval("return y and 1 or 2"), Some(2.));
    }

    #[test]
    fn getcurve_overloads() {
        assert_eq!(eval("return getcurve('script', 1)"), Some(12.5));
        assert_eq!(eval("return getcurve('script', 1, 1)"), Some(20.));
        assert_eq!(eval("return getcurve('script', 1, 1, 0, 3)"), Some(3.));
        assert_eq!(eval("return getcurve(5, 1, 1, 0, 3)"), Some(3.));
        assert_eq!(eval("return getcurve(5, 1)"), None);
        assert_eq!(
            eval("return getcurve('script', 99) == nil and 1 or 2"),
            Some(1.)
        );
        assert_eq!(
            eval("return getcurve('unknown', 1) == nil and 1 or 2"),
            Some(1.)
        );
    }

    #[test]
    fn endless_recursion_stops() {
        assert_eq!(eval("return getcurve('script', 2)"), Some(7.));
    }

    #[test]
    fn noise_overloads() {
        let base = eval("return noise()").unwrap();
        assert_eq!(eval("return noise(1, 1, 0, 1, 0)"), Some(base));
        assert_eq!(eval("return noise(2)"), Some(base * 2.));
        assert_eq!(eval("return noise(1, 1, 0, 1, 0, 0)"), None);
        assert_eq!(eval("return noise('a')"), None);
    }
}
