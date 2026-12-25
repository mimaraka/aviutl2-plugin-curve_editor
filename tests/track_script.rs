//! トラックバー移動スクリプト(`@Curve Editor.tra2`)のテスト。
//!
//! AviUtl2の`obj`のうちスクリプトが使う関数を、`lua.txt`の説明に沿って用意して実行する。

use std::cell::RefCell;
use std::rc::Rc;

use curve_editor::core::editor::Editor;
use curve_editor::core::script::CurveSource;
use curve_editor::core::types::EditMode;
use mlua::{Function, Lua, Table, Value, Variadic};

const SCRIPT: &str = include_str!("../resources/script/@Curve Editor.tra2");

/// 評価するトラックバーの状態。
#[derive(Clone)]
struct Track {
    /// 関連するトラックバーごとの、開始点・中間点・終了点の値。
    points: Vec<Vec<f64>>,
    /// `points`のうち、評価するトラックバー。
    axis: usize,
    /// 全体での位置(0~1)。
    progress: f64,
    param: f64,
}

impl Track {
    fn single(points: &[f64], progress: f64, param: i32) -> Self {
        Self {
            points: vec![points.to_vec()],
            axis: 0,
            progress,
            param: param.into(),
        }
    }
}

fn source(name: &str) -> &'static str {
    let header = format!("@{name}\n");
    let start = SCRIPT
        .match_indices(&header)
        .find(|&(at, _)| at == 0 || SCRIPT[..at].ends_with('\n'))
        .map(|(at, header)| at + header.len())
        .expect("the script exists");
    let body = &SCRIPT[start..];
    &body[..body.find("\n@").unwrap_or(body.len())]
}

fn to_number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(value) => Some(*value as f64),
        Value::Number(value) => Some(*value),
        _ => None,
    }
}

fn get_point(track: &Track, two_point: bool, args: &[Value]) -> Vec<Value> {
    // 中間点を無視する設定では、開始点と終了点だけが渡される
    let points: Vec<Vec<f64>> = track
        .points
        .iter()
        .map(|points| match two_point {
            true => vec![points[0], points[points.len() - 1]],
            false => points.clone(),
        })
        .collect();
    let count = points[track.axis].len();
    let sections = (count - 1) as f64;
    let number = |value: f64| vec![Value::Number(value)];
    let option = args.get(1).and_then(to_number);
    if let Some(index) = to_number(&args[0]) {
        let axis = track.axis as f64 + option.unwrap_or(0.);
        return match points[axis as usize].get(index as usize) {
            Some(&value) if index >= 0. => number(value),
            _ => vec![Value::Nil],
        };
    }
    let name = args[0].as_string().unwrap().to_str().unwrap().to_owned();
    match name.as_str() {
        "index" => number(track.progress * sections),
        "num" => number(count as f64),
        // 2秒のオブジェクトを、中間点で等分したことにする
        "time" => number(2. * option.map_or(track.progress, |index| index / sections)),
        "param" => number(track.param),
        "link" => vec![
            Value::Number(track.axis as f64),
            Value::Number(points.len() as f64),
        ],
        "default" => number(-1.),
        _ => panic!("unknown target: {name}"),
    }
}

fn interpolate(args: &[f64]) -> Vec<f64> {
    let t = args[0];
    (0..3)
        .map(|axis| {
            let [a, b, c, d] = [0, 1, 2, 3].map(|point| args[1 + point * 3 + axis]);
            0.5 * (2. * b
                + (c - a) * t
                + (2. * a - 5. * b + 4. * c - d) * t * t
                + (3. * b - a - 3. * c + d) * t * t * t)
        })
        .collect()
}

fn run(editor: &Rc<RefCell<Editor>>, name: &str, track: &Track) -> f64 {
    let source = source(name);
    let two_point = source.starts_with("--twopoint\n");
    let lua = Lua::new();
    let obj = lua.create_table().unwrap();
    let points = track.clone();
    let get_point = lua
        .create_function(move |_, args: Variadic<Value>| {
            Ok(Variadic::from_iter(get_point(&points, two_point, &args)))
        })
        .unwrap();
    let interpolation = lua
        .create_function(|_, args: Variadic<f64>| Ok(Variadic::from_iter(interpolate(&args))))
        .unwrap();
    let editor = editor.clone();
    let get_curve = lua
        .create_function(
            move |_, (mode, param, t, st, ed): (i32, i32, f64, f64, f64)| {
                let mode = EditMode::from_script_number(mode).unwrap();
                Ok(editor.borrow().curve_value(mode, param, t, st, ed))
            },
        )
        .unwrap();
    let module: Function = lua
        .create_function(move |lua, name: String| {
            assert_eq!(name, "curve_editor");
            let module: Table = lua.create_table()?;
            module.set("getcurve", get_curve.clone())?;
            Ok(module)
        })
        .unwrap();
    obj.set("getpoint", get_point).unwrap();
    obj.set("interpolation", interpolation).unwrap();
    obj.set("module", module).unwrap();
    lua.globals().set("obj", obj).unwrap();
    lua.load(source).eval().unwrap()
}

fn assert_near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
}

const PROGRESS: [f64; 7] = [0., 0.1, 0.25, 0.5, 0.6, 0.9, 1.];

#[test]
fn values_come_from_each_kind_of_curve() {
    let editor = Rc::new(RefCell::new(Editor::default()));
    for (name, mode) in [
        ("Type1", EditMode::Bezier),
        ("Type1", EditMode::Normal),
        ("Type1", EditMode::Script),
        ("Type2", EditMode::Elastic),
        ("Type2", EditMode::Bounce),
    ] {
        let param = editor.borrow().track_param(mode);
        for progress in PROGRESS {
            let points = [10., -20., 50.];
            let value = |param, progress, start, end| {
                let param = match mode {
                    EditMode::Script => param - 524288,
                    _ => param,
                };
                editor
                    .borrow()
                    .curve_value(mode, param, progress, start, end)
                    .unwrap()
            };
            let track = Track::single(&points, progress, param);
            let section = if progress * 2. < 1. { 0 } else { 1 };
            assert_near(
                run(&editor, name, &track),
                value(
                    param,
                    progress * 2. - section as f64,
                    points[section],
                    points[section + 1],
                ),
            );
            assert_near(
                run(&editor, &format!("{name}(中間点無視)"), &track),
                value(param, progress, points[0], points[2]),
            );
        }
    }
}

#[test]
fn unknown_curves_use_the_default_value() {
    let editor = Rc::new(RefCell::new(Editor::default()));
    for name in ["Type1", "Type1(中間点無視)", "Type2", "Type2(中間点無視)"] {
        let track = Track::single(&[0., 100.], 0.5, 0);
        assert_eq!(run(&editor, name, &track), -1.);
    }
    // 補間では、カーブがなければ経過時間をそのまま使って動く
    for name in ["Type1(補間)", "Type2(補間)"] {
        let values = PROGRESS.map(|progress| {
            let track = Track::single(&[0., 100.], progress, 0);
            run(&editor, name, &track)
        });
        assert_near(values[0], 0.);
        assert_near(values[3], 50.);
        assert_near(values[6], 100.);
        assert!(values.is_sorted());
    }
}

#[test]
fn interpolation_follows_a_smooth_path() {
    let editor = Rc::new(RefCell::new(Editor::default()));
    let param = editor.borrow().track_param(EditMode::Bezier);
    let points = vec![
        vec![0., 100., 100., 300.],
        vec![0., 0., 100., 50.],
        vec![0., 10., 0., 0.],
    ];
    let position = |progress: f64| {
        [0, 1, 2].map(|axis| {
            let track = Track {
                points: points.clone(),
                axis,
                progress,
                param: param.into(),
            };
            run(&editor, "Type1(補間)", &track)
        })
    };
    for (progress, point) in [(0., 0), (1., 3)] {
        for (axis, value) in position(progress).into_iter().enumerate() {
            assert_near(value, points[axis][point]);
        }
    }
    // 既定のカーブは等速なので、区間の長さが違っても、途切れずに同じくらいの速さで進む
    let steps: Vec<_> = (0..=20).map(|i| position(f64::from(i) / 20.)).collect();
    let distances: Vec<f64> = steps
        .windows(2)
        .map(|pair| {
            let square = |axis: usize| (pair[1][axis] - pair[0][axis]).powi(2);
            (square(0) + square(1) + square(2)).sqrt()
        })
        .collect();
    let average = distances.iter().sum::<f64>() / distances.len() as f64;
    for distance in distances {
        assert!(
            (0.4..1.6).contains(&(distance / average)),
            "{distance} / {average}"
        );
    }
}

#[test]
fn interpolation_handles_resting_points() {
    let editor = Rc::new(RefCell::new(Editor::default()));
    for points in [
        &[5., 5.][..],
        &[5., 5., 5.],
        &[0., 0., 10.],
        &[0., 10., 10.],
    ] {
        for progress in PROGRESS {
            let track = Track::single(points, progress, 0);
            let value = run(&editor, "Type1(補間)", &track);
            assert!(value.is_finite());
            if progress == 0. {
                assert_near(value, points[0]);
            } else if progress == 1. {
                assert_near(value, points[points.len() - 1]);
            }
        }
    }
}
