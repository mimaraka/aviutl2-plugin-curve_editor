//! 元のプラグイン(C++)のカーブの動作との比較。
//!
//! `tests/original/ops.txt`の操作を順に実行し、1操作ごとの状態を、元のソースコードを
//! そのままコンパイルして得た結果(`expected.txt`)と比べる。

use std::fmt::Write;
use std::path::{Path, PathBuf};

use curve_editor::core::curve::normal::NormalCurve;
use curve_editor::core::curve::segment::{
    HandleSide, MoveContext, Segment, Shape, begin_move_anchor, begin_move_handle, end_move_anchor,
    end_move_handle, move_anchor, move_handle,
};
use curve_editor::core::curve::{Curve, velocity};
use curve_editor::core::editor::Editor;
use curve_editor::core::geom::Point;
use curve_editor::core::keys::Modifiers;
use curve_editor::core::modifier::{Modifier, ModifierKind};
use curve_editor::core::strings::Strings;
use curve_editor::core::types::{Language, SegmentType};
use serde_json::Value;

struct Replay {
    curve: Curve,
    ctx: MoveContext,
    strings: Strings,
    output: String,
}

/// 空白区切りの引数。
struct Args<'a>(std::str::SplitWhitespace<'a>);

impl Args<'_> {
    fn text(&mut self) -> &str {
        self.0.next().unwrap()
    }
    fn real(&mut self) -> f64 {
        self.text().parse().unwrap()
    }
    fn int<T: TryFrom<i64, Error: std::fmt::Debug>>(&mut self) -> T {
        T::try_from(self.text().parse::<i64>().unwrap()).unwrap()
    }
    fn flag(&mut self) -> bool {
        self.int::<u8>() != 0
    }
    fn side(&mut self) -> HandleSide {
        if self.flag() {
            HandleSide::Right
        } else {
            HandleSide::Left
        }
    }
    fn point(&mut self) -> Point {
        Point::new(self.real(), self.real())
    }
}

impl Replay {
    fn new() -> Self {
        Self {
            curve: Curve::Normal(NormalCurve::default()),
            ctx: MoveContext {
                keys: Modifiers::default(),
                align_handle: true,
            },
            strings: Strings::load(Language::Japanese, Language::Japanese),
            output: String::new(),
        }
    }

    fn segments(&mut self) -> &mut [Segment] {
        match &mut self.curve {
            Curve::Normal(curve) => curve.segments_mut(),
            Curve::Segment(segment) => std::slice::from_mut(segment),
            _ => unreachable!(),
        }
    }

    fn normal(&mut self) -> &mut NormalCurve {
        match &mut self.curve {
            Curve::Normal(curve) => curve,
            _ => panic!("not a normal curve"),
        }
    }

    /// 対象の区間の添字。区間の数を超えたら先頭に戻る。
    fn index(&mut self, args: &mut Args<'_>) -> usize {
        args.int::<usize>() % self.segments().len()
    }

    fn run(&mut self, line: &str) {
        let mut args = Args(line.split_whitespace());
        let op = args.text().to_owned();
        let ctx = self.ctx;
        match op.as_str() {
            "new" => {
                let editor = Editor::default();
                self.curve = match args.text() {
                    "normal" => Curve::Normal(NormalCurve::default()),
                    "bezier" => Curve::Segment(editor.bezier),
                    "elastic" => Curve::Segment(editor.elastic),
                    "bounce" => Curve::Segment(editor.bounce),
                    kind => panic!("unknown kind: {kind}"),
                };
            }
            "keys" => {
                self.ctx.keys = Modifiers {
                    shift: args.flag(),
                    alt: args.flag(),
                    ctrl: args.flag(),
                };
            }
            "align" => self.ctx.align_handle = args.flag(),
            "lock" => self.curve.as_mut().set_locked(args.flag()),
            "clear" => match &mut self.curve {
                Curve::Normal(curve) => curve.clear(),
                _ => self.segments()[0].clear(),
            },
            "add" => {
                let point = args.point();
                self.normal().add_anchor(point, args.real());
            }
            "del" => {
                let index = self.index(&mut args);
                let id = self.segments()[index].id();
                self.normal().remove_segment(id);
            }
            "type" => {
                let index = self.index(&mut args);
                let id = self.segments()[index].id();
                let segment_type = SegmentType::from_i64(args.int()).unwrap();
                self.normal().replace_segment(id, segment_type);
            }
            "rev" => match &mut self.curve {
                Curve::Normal(curve) => curve.reverse(),
                _ => self.segments()[0].reverse(true),
            },
            "revseg" => {
                let index = self.index(&mut args);
                let id = self.segments()[index].id();
                self.normal().reverse_segment(id);
            }
            "hb" => {
                let index = self.index(&mut args);
                let (side, scale) = (args.side(), args.point());
                begin_move_handle(self.segments(), index, side, scale, ctx);
            }
            "hm" => {
                let index = self.index(&mut args);
                let (side, pos, keep_angle) = (args.side(), args.point(), args.flag());
                move_handle(self.segments(), index, side, pos, keep_angle, ctx);
            }
            "he" => {
                let index = self.index(&mut args);
                end_move_handle(self.segments(), index, args.side());
            }
            // 元のプラグインは、ハンドルを離した後も最後に押されていたキーの状態を使い続ける。
            // その影響を除いて比べるため、キーを離した状態で全てのハンドルに触れる
            "release" => {
                for index in 0..self.segments().len() {
                    for side in [HandleSide::Left, HandleSide::Right] {
                        let scale = Point::new(100., 100.);
                        begin_move_handle(self.segments(), index, side, scale, ctx);
                        end_move_handle(self.segments(), index, side);
                    }
                }
            }
            "ab" => {
                let index = self.index(&mut args);
                begin_move_anchor(self.segments(), index, args.side());
            }
            "am" => {
                let index = self.index(&mut args);
                let side = args.side();
                move_anchor(self.segments(), index, side, args.point());
            }
            "ae" => {
                let index = self.index(&mut args);
                end_move_anchor(self.segments(), index, args.side());
            }
            "match" => {
                let index = self.index(&mut args);
                let side = args.side();
                self.normal()
                    .match_handle_angle(index, side, args.point(), ctx);
            }
            "amp" => {
                let index = self.index(&mut args);
                let Segment { base, shape } = &mut self.segments()[index];
                if let Shape::Elastic(elastic) = shape {
                    elastic.set_amp_handle(base, args.real());
                }
            }
            "freq" => {
                let index = self.index(&mut args);
                let Segment { base, shape } = &mut self.segments()[index];
                if let Shape::Elastic(elastic) = shape {
                    elastic.set_freq_decay_handle(base, args.point());
                }
            }
            "bounce" => {
                let index = self.index(&mut args);
                let Segment { base, shape } = &mut self.segments()[index];
                if let Shape::Bounce(bounce) = shape {
                    bounce.set_handle(base, args.point());
                }
            }
            "code" => {
                let index = self.index(&mut args);
                self.segments()[index].decode(args.int());
            }
            "params" => {
                let index = self.index(&mut args);
                let params: Vec<f64> = args.0.map(|text| text.parse().unwrap()).collect();
                let segment = &mut self.segments()[index];
                if segment.segment_type() != SegmentType::Linear {
                    let applied = u8::from(segment.set_params(&params));
                    let line = format!("R {applied} {}\n", segment.params_string(4));
                    self.output.push_str(&line);
                }
            }
            "mod" => {
                let on_segment = args.flag();
                let index = self.index(&mut args);
                let kind = args.int::<u8>();
                let v: Vec<f64> = args.0.map(|text| text.parse().unwrap()).collect();
                let kind = match kind {
                    0 => ModifierKind::Discretization {
                        sampling_resolution: v[0] as u32,
                        quantization_resolution: v[1] as u32,
                    },
                    1 => ModifierKind::Noise {
                        seed: v[0] as i32,
                        amplitude: v[1],
                        frequency: v[2],
                        phase: v[3],
                        octaves: v[4] as i32,
                        decay_sharpness: v[5],
                    },
                    2 => ModifierKind::SineWave {
                        amplitude: v[0],
                        frequency: v[1],
                        phase: v[2],
                    },
                    _ => ModifierKind::SquareWave {
                        amplitude: v[0],
                        frequency: v[1],
                        phase: v[2],
                    },
                };
                let modifier = Modifier::new(kind, &self.strings);
                match &mut self.curve {
                    Curve::Normal(curve) if !on_segment => curve.base.modifiers.push(modifier),
                    _ => self.segments()[index].base.modifiers.push(modifier),
                }
            }
            "json" => {
                let data = self.curve.to_json();
                writeln!(self.output, "J {data}").unwrap();
                let loaded = Curve::from_json(&data, &self.strings);
                writeln!(self.output, "L {}", u8::from(loaded.is_some())).unwrap();
                if let Some(loaded) = loaded {
                    self.curve = loaded;
                }
            }
            _ => panic!("unknown op: {line}"),
        }
        self.print_state();
    }

    fn print_state(&mut self) {
        let mut items = vec!["S".to_owned(), self.segments().len().to_string()];
        for segment in self.segments() {
            let base = &segment.base;
            let flag = |value: bool| u8::from(value).to_string();
            let mut numbers = vec![base.start.x, base.start.y, base.end.x, base.end.y];
            let mut state = None;
            match &segment.shape {
                Shape::Linear => {}
                Shape::Bezier(_) => {
                    for side in [HandleSide::Left, HandleSide::Right] {
                        let pos = segment.handle(side).unwrap();
                        numbers.extend([pos.x, pos.y]);
                    }
                    numbers.push(f64::from(u8::from(segment.is_moving_symmetrically())));
                }
                Shape::Elastic(elastic) => {
                    let handle = elastic.freq_decay_handle(base);
                    let root = elastic.freq_decay_root_y(base);
                    state = Some(elastic.reversed);
                    numbers.extend([elastic.amp_handle_y(base), handle.x, handle.y, root]);
                }
                Shape::Bounce(bounce) => {
                    let handle = bounce.handle(base);
                    state = Some(bounce.reversed);
                    numbers.extend([handle.x, handle.y]);
                }
            }
            if let Some(reversed) = state {
                numbers.insert(4, f64::from(u8::from(reversed)));
            }
            items.extend([
                segment.name().to_owned(),
                flag(base.locked),
                flag(segment.is_default()),
            ]);
            items.extend(numbers.iter().map(f64::to_string));
            items.extend(segment.encode().map(|code| code.to_string()));
        }
        let curve = self.curve.as_ref();
        let value = |progress, start, end| curve.graph_value(progress, start, end).unwrap();
        for progress in [0., 0.013, 0.2, 0.37, 0.5, 0.731, 0.9, 1.] {
            items.push(value(progress, 0., 1.).to_string());
            items.push(value(progress, 30., -50.).to_string());
            items.push(velocity(|progress| value(progress, 0., 1.), progress).to_string());
        }
        self.output.push_str(&items.join(" "));
        self.output.push('\n');
    }
}

fn same_number(actual: f64, expected: f64) -> bool {
    let scale = expected.abs().max(1.);
    actual == expected || (actual - expected).abs() <= 1e-6 * scale
}

fn same_json(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => {
            same_number(a.as_f64().unwrap(), b.as_f64().unwrap())
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_json(a, b))
        }
        // 元のプラグインにない項目が増えているのは構わない
        (Value::Object(a), Value::Object(b)) => b
            .iter()
            .all(|(key, b)| key == "name" || a.get(key).is_some_and(|a| same_json(a, b))),
        (a, b) => a == b,
    }
}

/// 一致しない項目の位置を返す。
fn difference(actual: &str, expected: &str) -> Option<usize> {
    if let (Some(a), Some(b)) = (actual.strip_prefix("J "), expected.strip_prefix("J ")) {
        let parse = |text| serde_json::from_str::<Value>(text).unwrap();
        return (!same_json(&parse(a), &parse(b))).then_some(0);
    }
    let split = |text: &str| -> Vec<String> { text.split_whitespace().map(Into::into).collect() };
    let (actual, expected) = (split(actual), split(expected));
    if actual.len() != expected.len() {
        return Some(actual.len().min(expected.len()));
    }
    let velocities = expected.len().saturating_sub(24);
    (0..expected.len()).find(|&index| {
        let (a, b) = (&actual[index], &expected[index]);
        let is_velocity = index >= velocities && (index - velocities) % 3 == 2;
        match (a.parse::<f64>(), b.parse::<f64>()) {
            // 速度は値の差を1e-6で割って求めるので、誤差が大きくなる
            (Ok(a), Ok(b)) if is_velocity => (a - b).abs() > 1e-3 * b.abs().max(1.),
            (Ok(a), Ok(b)) => !same_number(a, b),
            _ => a != b,
        }
    })
}

#[test]
fn behaves_like_the_original() {
    // 別に生成した操作列を比べるときは、環境変数でディレクトリを指定する
    let custom_dir = std::env::var_os("CURVE_EDITOR_REPLAY").map(PathBuf::from);
    let shown = if custom_dir.is_some() { usize::MAX } else { 4 };
    let dir =
        custom_dir.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/original"));
    let ops = std::fs::read_to_string(dir.join("ops.txt")).unwrap();
    let expected = std::fs::read_to_string(dir.join("expected.txt")).unwrap();
    let mut expected = expected.lines();
    let mut replay = Replay::new();
    let mut sequence = Vec::new();
    let mut differences = Vec::new();
    let mut diverged = false;
    for (number, op) in ops.lines().enumerate() {
        if op.starts_with("new") {
            sequence.clear();
            diverged = false;
        }
        sequence.push(op);
        replay.output.clear();
        replay.run(op);
        for actual in replay.output.lines() {
            let expected = expected.next().unwrap();
            // 一度ずれた後の操作は、結果が違っていて当然なので数えない
            if diverged {
                continue;
            }
            // 幅のない区間では、元のプラグインのハンドルの座標がNaNになることがある
            if expected.contains("nan") || expected.contains("null") {
                diverged = true;
                continue;
            }
            if let Some(index) = difference(actual, expected) {
                diverged = true;
                differences.push(format!(
                    "line {}, item {index}\n  ops: {}\n  actual:   {actual}\n  expected: {expected}",
                    number + 1,
                    sequence.join("; ")
                ));
            }
        }
    }
    assert!(expected.next().is_none());
    let count = differences.len();
    differences.truncate(shown);
    assert!(
        count == 0,
        "{count} differences\n{}",
        differences.join("\n")
    );
}
