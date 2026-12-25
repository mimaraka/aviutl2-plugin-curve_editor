//! プロジェクトファイルに保存するカーブ。

use serde_json::{Value, json};

use super::curve::normal::NormalCurve;
use super::curve::script::ScriptCurve;
use super::editor::{Editor, IndexedCurves};
use super::json::get_bool;
use super::strings::Strings;

const VERSION: i64 = 1;

pub fn to_json(editor: &Editor) -> Value {
    let normal: Vec<Value> = editor
        .normal
        .curves()
        .iter()
        .map(|curve| json!({ "locked": curve.base.locked, "curve": curve.to_json() }))
        .collect();
    let script: Vec<Value> = editor
        .script
        .curves()
        .iter()
        .map(|curve| json!({ "locked": curve.locked, "curve": curve.to_json() }))
        .collect();
    json!({ "version": VERSION, "normal": normal, "script": script })
}

/// 保存したカーブを復元する。データが壊れている場合は何も変更せずに`false`を返す。
pub fn load_json(editor: &mut Editor, data: &Value, strings: &Strings) -> bool {
    let Some((normal, script)) = parse(data, strings) else {
        return false;
    };
    editor.reset_indexed();
    editor.normal = IndexedCurves::from_curves(normal);
    editor.script = IndexedCurves::from_curves(script);
    true
}

fn parse(data: &Value, strings: &Strings) -> Option<(Vec<NormalCurve>, Vec<ScriptCurve>)> {
    if data.get("version")?.as_i64()? != VERSION {
        return None;
    }
    let normal = data
        .get("normal")?
        .as_array()?
        .iter()
        .map(|item| {
            let mut curve = NormalCurve::from_json(item.get("curve")?, strings)?;
            curve.set_locked(get_bool(item, "locked")?);
            Some(curve)
        })
        .collect::<Option<_>>()?;
    let script = data
        .get("script")?
        .as_array()?
        .iter()
        .map(|item| {
            let mut curve = ScriptCurve::from_json(item.get("curve")?)?;
            curve.locked = get_bool(item, "locked")?;
            Some(curve)
        })
        .collect::<Option<_>>()?;
    Some((normal, script))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::Point;
    use crate::core::modifier::{Modifier, ModifierKind};
    use crate::core::types::{EditMode, Language, SegmentType};

    #[test]
    fn json_round_trip() {
        let strings = Strings::load(Language::English, Language::English);
        let mut editor = Editor::default();
        let curve = editor.normal.current_mut();
        assert!(curve.add_anchor(Point::new(0.3, 0.7), 200.));
        let id = curve.segments()[1].id();
        assert!(curve.replace_segment(id, SegmentType::Elastic));
        for kind in ModifierKind::defaults() {
            curve.base.modifiers.push(Modifier::new(kind, &strings));
        }
        curve.base.modifiers[1].enabled = false;
        curve.base.modifiers[1].name = "無効".into();
        curve.segments_mut()[1].reverse(true);
        curve.set_locked(true);
        editor.set_index(EditMode::Script, 1);
        editor
            .script
            .current_mut()
            .set_script("return t\n-- 日本語".into());

        // プロジェクトファイルと同じく、文字列を経由する
        let json = to_json(&editor).to_string();
        let mut loaded = Editor::default();
        assert!(load_json(
            &mut loaded,
            &serde_json::from_str(&json).unwrap(),
            &strings
        ));
        assert_eq!(to_json(&loaded).to_string(), json);
        assert!(loaded.normal.current().segments()[1].base.locked);
        for i in 0..=1000 {
            let t = f64::from(i) / 1000.;
            assert_eq!(
                loaded.normal.current().value(t, 3., 7.),
                editor.normal.current().value(t, 3., 7.)
            );
        }
    }

    #[test]
    fn broken_data_changes_nothing() {
        let strings = Strings::load(Language::English, Language::English);
        let mut editor = Editor::default();
        editor.set_index(EditMode::Normal, 1);
        assert!(!load_json(&mut editor, &json!({ "version": 1 }), &strings));
        assert!(!load_json(&mut editor, &json!({ "version": 2 }), &strings));
        assert_eq!(editor.normal.len(), 2);
    }
}
