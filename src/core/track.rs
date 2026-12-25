//! トラックバーへのカーブの適用。
//!
//! トラックバーの設定値は、エイリアスファイルと同じ形式の文字列で読み書きする。
//!
//! ```text
//! 値,値,…,移動方法,フラグ|参照式|設定値|時間制御
//! ```
//!
//! `|`で区切られた部分は、使っているものだけが並ぶ。移動しないトラックバーでは値が1つだけになる。

use serde_json::{Value, json};

use super::json::{get_str, get_u32};
use super::types::{ApplyMode, EditMode};

/// トラックバー移動スクリプトのファイル名(`resources/script/@Curve Editor.tra2`)。
const SCRIPT_FILE: &str = "@Curve Editor";
/// 中間点を無視する移動方法であることを示すフラグ。
const FLAG_TWO_POINT: u32 = 4;
/// 参照式を使っていることを示すフラグ。
const FLAG_REFERENCE: u32 = 8;

/// トラックバーに設定する移動方法。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    pub name: String,
    /// カーブのコードかID。
    pub param: i32,
    /// 中間点を無視し、始点と終点の値だけを使うか。
    pub two_point: bool,
}

impl Movement {
    pub fn new(mode: EditMode, apply_mode: ApplyMode, param: i32) -> Self {
        // 振動とバウンスのコードは、ほかのカーブのコードやIDと区別できない
        let script = match mode {
            EditMode::Elastic | EditMode::Bounce => "Type2",
            _ => "Type1",
        };
        let suffix = match apply_mode {
            ApplyMode::Normal => "",
            ApplyMode::IgnoreMidPoint => "(中間点無視)",
            ApplyMode::Interpolate => "(補間)",
        };
        Self {
            name: format!("{script}{suffix}{SCRIPT_FILE}"),
            param,
            two_point: apply_mode == ApplyMode::IgnoreMidPoint,
        }
    }
}

/// トラックバーの設定値。値は桁数を変えないように、文字列のまま扱う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackValue<'a> {
    points: Vec<&'a str>,
    movement: Option<&'a str>,
    flags: u32,
}

impl<'a> TrackValue<'a> {
    /// トラックバーの設定値として解釈できなければ`None`を返す。
    pub fn parse(text: &'a str) -> Option<Self> {
        let fields: Vec<_> = text.split('|').next()?.split(',').collect();
        let (points, movement, flags) = match fields.as_slice() {
            [_] => (fields, None, 0),
            [points @ .., movement, flags] if !points.is_empty() => {
                (points.to_vec(), Some(*movement), flags.parse().ok()?)
            }
            _ => return None,
        };
        let is_number = |point: &&str| point.parse().is_ok_and(f64::is_finite);
        points.iter().all(is_number).then_some(Self {
            points,
            movement,
            flags,
        })
    }

    /// 参照式を使っているか。
    pub fn has_reference(&self) -> bool {
        self.flags & FLAG_REFERENCE != 0
    }

    /// Curve Editorの移動方法を使っているか。
    pub fn uses_curve_editor(&self) -> bool {
        self.movement
            .is_some_and(|name| name.ends_with(SCRIPT_FILE))
    }

    /// 移動方法を`movement`に置き換えた設定値を作る。
    ///
    /// 加減速と時間制御の設定は引き継がない。`sections`は、中間点で区切られた区間の数。
    /// 中間点の値がない場合は、`value_at`で得た各区間の始点での値を使う。
    pub fn with_movement(
        &self,
        movement: &Movement,
        sections: usize,
        value_at: impl Fn(usize) -> Option<f64>,
    ) -> Option<String> {
        let (first, last) = (*self.points.first()?, *self.points.last()?);
        let mut points = Vec::new();
        if movement.two_point {
            points.extend([first.to_owned(), last.to_owned()]);
        } else if self.points.len() == sections + 1 {
            points.extend(self.points.iter().map(|&point| point.to_owned()));
        } else {
            let precision = first
                .split_once('.')
                .map_or(0, |(_, fraction)| fraction.len());
            points.push(first.to_owned());
            for section in 1..sections {
                points.push(match self.points.len() {
                    1 => first.to_owned(),
                    _ => format!("{:.precision$}", value_at(section)?),
                });
            }
            points.push(last.to_owned());
        }
        let flags = if movement.two_point {
            FLAG_TWO_POINT
        } else {
            0
        };
        Some(format!(
            "{},{},{flags}|{}",
            points.join(","),
            movement.name,
            movement.param
        ))
    }
}

/// トラックバー1つ分の情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// 設定項目の名前。言語の設定によらない。
    pub name: String,
    /// 画面に表示する名前。
    pub label: String,
    /// Curve Editorのカーブを適用済みか。
    pub applied: bool,
    /// カーブを適用できるか。
    pub editable: bool,
    /// 連動するトラックバーのグループの名前と、グループに属するトラックバーの数。
    pub group: Option<(String, usize)>,
}

/// 選択中のオブジェクトの、カーブを適用できるエフェクト。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectTracks {
    /// エフェクトの名前。言語の設定によらない。
    pub name: String,
    /// 画面に表示する名前。
    pub label: String,
    /// 同じ名前のエフェクトの中での番号。0から始まる。
    pub index: usize,
    /// 「標準描画」や「映像再生」などの、メディアの出力か。
    pub is_output: bool,
    pub locked: bool,
    pub tracks: Vec<Track>,
}

impl EffectTracks {
    /// X・Y・Zのように連動するトラックバーをまとめる。
    pub fn groups(&self) -> Vec<Vec<&Track>> {
        let mut groups: Vec<Vec<&Track>> = Vec::new();
        for track in &self.tracks {
            let linked = track.group.as_ref().and_then(|group| {
                groups.iter_mut().find(|tracks| {
                    tracks[0].group.as_ref() == Some(group) && tracks.len() < group.1
                })
            });
            match linked {
                Some(tracks) => tracks.push(track),
                None => groups.push(vec![track]),
            }
        }
        groups
    }
}

/// 選択中のオブジェクトのトラックバー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// 選択中のすべてのオブジェクトのID。
    pub objects: Vec<i64>,
    /// 設定ウィンドウに表示しているオブジェクトのエフェクト。オブジェクトが持つ順に並ぶ。
    pub effects: Vec<EffectTracks>,
}

impl Selection {
    /// エフェクトを、オブジェクトの設定ウィンドウに並んでいる順に返す。
    ///
    /// オブジェクトは入力、出力、フィルタ効果の順に持つが、設定ウィンドウでは出力が入力より上に表示される。
    pub fn effects_in_window_order(&self) -> impl Iterator<Item = &EffectTracks> {
        let outputs = self.effects.iter().filter(|effect| effect.is_output);
        let others = self.effects.iter().filter(|effect| !effect.is_output);
        outputs.chain(others)
    }
}

/// カーブを適用するトラックバー。同じエフェクトを持つ、選択中のすべてのオブジェクトが対象になる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackTarget {
    pub objects: Vec<i64>,
    pub effect: String,
    pub effect_index: usize,
    pub tracks: Vec<String>,
}

impl TrackTarget {
    /// WebUIに渡し、選ばれたときにそのまま返してもらうための形式。
    pub fn to_json(&self) -> Value {
        // JavaScriptの数値では大きなIDを正確に表せないので、文字列にする
        let objects: Vec<_> = self.objects.iter().map(i64::to_string).collect();
        json!({
            "objects": objects,
            "effect": self.effect,
            "effectIndex": self.effect_index,
            "tracks": self.tracks,
        })
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let texts = |key: &str| {
            value
                .get(key)?
                .as_array()?
                .iter()
                .map(Value::as_str)
                .collect()
        };
        let (objects, tracks): (Option<Vec<_>>, Option<Vec<_>>) =
            (texts("objects"), texts("tracks"));
        Some(Self {
            objects: objects?
                .into_iter()
                .map(|id| id.parse().ok())
                .collect::<Option<_>>()?,
            effect: get_str(value, "effect")?.to_owned(),
            effect_index: get_u32(value, "effectIndex")? as usize,
            tracks: tracks?.into_iter().map(ToOwned::to_owned).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(text: &str, apply_mode: ApplyMode, sections: usize) -> Option<String> {
        let movement = Movement::new(EditMode::Bezier, apply_mode, 123);
        TrackValue::parse(text)?
            .with_movement(&movement, sections, |section| Some(section as f64 + 0.25))
    }

    #[test]
    fn movements_exist_in_the_script_file() {
        let script = include_str!("../../resources/script/@Curve Editor.tra2");
        let sections: Vec<_> = script
            .split("\n@")
            .map(|section| section.trim_start_matches('@').split_once('\n').unwrap())
            .map(|(name, body)| (name.trim_end().to_owned(), body.contains("--twopoint")))
            .collect();
        assert_eq!(sections.len(), 6);
        for mode in EditMode::ALL {
            for apply_mode in ApplyMode::ALL {
                let movement = Movement::new(mode, apply_mode, 1);
                let name = movement.name.strip_suffix(SCRIPT_FILE).unwrap();
                let section = (name.to_owned(), movement.two_point);
                assert!(sections.contains(&section), "{section:?}");
            }
        }
    }

    #[test]
    fn movement_is_replaced() {
        // 移動しないトラックバー
        let still = "12.50";
        assert_eq!(
            replace(still, ApplyMode::Normal, 1).unwrap(),
            "12.50,12.50,Type1@Curve Editor,0|123"
        );
        assert_eq!(
            replace(still, ApplyMode::Interpolate, 3).unwrap(),
            "12.50,12.50,12.50,12.50,Type1(補間)@Curve Editor,0|123"
        );
        assert_eq!(
            replace(still, ApplyMode::IgnoreMidPoint, 3).unwrap(),
            "12.50,12.50,Type1(中間点無視)@Curve Editor,4|123"
        );

        // 各点の値は残し、加減速・設定値・時間制御は引き継がない
        let moving = "0.0,-5.5,100.0,直線移動(時間制御),3|7|0,0,0.25,0.25,1,1,0.25,0.25";
        assert_eq!(
            replace(moving, ApplyMode::Normal, 2).unwrap(),
            "0.0,-5.5,100.0,Type1@Curve Editor,0|123"
        );
        assert_eq!(
            replace(moving, ApplyMode::IgnoreMidPoint, 2).unwrap(),
            "0.0,100.0,Type1(中間点無視)@Curve Editor,4|123"
        );
    }

    #[test]
    fn missing_midpoints_are_filled() {
        let two_point = "0.00,100.00,ランダム移動,4|0.0001";
        assert_eq!(
            replace(two_point, ApplyMode::Normal, 3).unwrap(),
            "0.00,1.25,2.25,100.00,Type1@Curve Editor,0|123"
        );
        // 中間点がなければ、値の数は変わらない
        assert_eq!(
            replace(two_point, ApplyMode::Normal, 1).unwrap(),
            "0.00,100.00,Type1@Curve Editor,0|123"
        );
        let movement = Movement::new(EditMode::Bounce, ApplyMode::Normal, -1);
        let value = TrackValue::parse(two_point).unwrap();
        assert_eq!(value.with_movement(&movement, 3, |_| None), None);
    }

    #[test]
    fn values_are_classified() {
        let parse = |text| TrackValue::parse(text).unwrap();
        assert!(!parse("0").uses_curve_editor());
        assert!(!parse("0,1,直線移動,0").uses_curve_editor());
        assert!(parse("0,1,Type2(補間)@Curve Editor,0|1").uses_curve_editor());
        assert!(!parse("0,1,直線移動,3").has_reference());
        assert!(parse("0,1,直線移動,8|$").has_reference());
        for text in [
            "",
            "テキスト",
            "0,1",
            "a,1,直線移動,0",
            "0,1,直線移動,x",
            "nan",
        ] {
            assert_eq!(TrackValue::parse(text), None, "{text}");
        }
    }

    #[test]
    fn target_survives_the_round_trip() {
        let target = TrackTarget {
            objects: vec![1, i64::MAX, i64::MIN],
            effect: "標準描画".to_owned(),
            effect_index: 2,
            tracks: vec!["X".to_owned(), "Y".to_owned()],
        };
        let mut json = target.to_json();
        assert_eq!(TrackTarget::from_json(&json), Some(target));
        json["objects"][1] = "x".into();
        assert_eq!(TrackTarget::from_json(&json), None);
        assert_eq!(TrackTarget::from_json(&Value::Null), None);
    }

    #[test]
    fn effects_are_ordered_as_in_the_settings_window() {
        let order = |effects: &[(&str, usize, bool)]| -> Vec<_> {
            let selection = Selection {
                objects: vec![1],
                effects: effects
                    .iter()
                    .map(|&(name, index, is_output)| EffectTracks {
                        name: name.to_owned(),
                        label: name.to_owned(),
                        index,
                        is_output,
                        locked: false,
                        tracks: Vec::new(),
                    })
                    .collect(),
            };
            let effects = selection.effects_in_window_order();
            effects
                .map(|effect| format!("{}:{}", effect.name, effect.index))
                .collect()
        };
        assert_eq!(
            order(&[("図形", 0, false), ("標準描画", 0, true)]),
            ["標準描画:0", "図形:0"]
        );
        // フィルタ効果の順番は変えない
        assert_eq!(
            order(&[
                ("動画ファイル", 0, false),
                ("映像再生", 0, true),
                ("ぼかし", 0, false),
                ("縁取り", 0, false),
                ("ぼかし", 1, false),
            ]),
            [
                "映像再生:0",
                "動画ファイル:0",
                "ぼかし:0",
                "縁取り:0",
                "ぼかし:1"
            ]
        );
        // 出力を持たないオブジェクト
        assert_eq!(
            order(&[("グループ制御", 0, false), ("ぼかし", 0, false)]),
            ["グループ制御:0", "ぼかし:0"]
        );
    }

    #[test]
    fn linked_tracks_are_grouped() {
        let track = |name: &str, group: Option<(&str, usize)>| Track {
            name: name.to_owned(),
            label: name.to_owned(),
            applied: false,
            editable: true,
            group: group.map(|(name, count)| (name.to_owned(), count)),
        };
        let effect = EffectTracks {
            name: "標準描画".to_owned(),
            label: "標準描画".to_owned(),
            index: 0,
            is_output: true,
            locked: false,
            tracks: vec![
                track("X", Some(("座標", 3))),
                track("Y", Some(("座標", 3))),
                track("拡大率", None),
                track("Z", Some(("座標", 3))),
                track("X2", Some(("座標", 3))),
                track("透明度", None),
            ],
        };
        let names: Vec<Vec<_>> = effect
            .groups()
            .iter()
            .map(|tracks| tracks.iter().map(|track| track.name.as_str()).collect())
            .collect();
        assert_eq!(
            names,
            [
                vec!["X", "Y", "Z"],
                vec!["拡大率"],
                vec!["X2"],
                vec!["透明度"]
            ]
        );
    }
}
