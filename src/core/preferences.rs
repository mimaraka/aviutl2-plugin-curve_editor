//! 環境設定ダイアログで変更する設定。

use serde_json::{Map, Value, json};

use super::json::{as_f64, as_i64, from_f32};
use super::strings::{StringId, Strings};
use super::types::{Language, PresetApplyTarget, Theme};

#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub language: Language,
    pub theme: Theme,
    /// WindowsのCOLORREF(0x00BBGGRR)。
    pub curve_color: u32,
    pub curve_thickness: f32,
    pub curve_resolution: u32,
    pub show_popup: bool,
    pub show_trace: bool,
    pub auto_copy: bool,
    pub auto_apply: bool,
    pub invert_wheel: bool,
    pub notify_update: bool,
    pub show_bg_image: bool,
    /// ファイルのパスまたはURL。
    pub bg_image_path: String,
    pub bg_image_opacity: f32,
    pub apply_button_height: u32,
    pub enable_hotkeys: bool,
    pub enable_animation: bool,
    pub word_wrap: bool,
    pub preset_apply_target: PresetApplyTarget,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::Automatic,
            theme: Theme::Dark,
            curve_color: rgb(136, 176, 196),
            curve_thickness: 1.5,
            curve_resolution: 400,
            show_popup: true,
            show_trace: true,
            auto_copy: false,
            auto_apply: true,
            invert_wheel: false,
            notify_update: true,
            show_bg_image: false,
            bg_image_path: String::new(),
            bg_image_opacity: 0.3,
            apply_button_height: 52,
            enable_hotkeys: true,
            enable_animation: true,
            word_wrap: false,
            preset_apply_target: PresetApplyTarget::NewId,
        }
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

impl Preferences {
    /// CSSの`#rrggbb`形式。
    pub fn curve_color_css(&self) -> String {
        let [r, g, b, _] = self.curve_color.to_le_bytes();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// 設定ファイルにも、環境設定ダイアログの現在値にも使うJSON。
    pub fn to_json(&self) -> Value {
        json!({
            "language": self.language.as_i32(),
            "theme": self.theme.as_i32(),
            "curve_color": self.curve_color,
            "curve_thickness": from_f32(self.curve_thickness),
            "curve_resolution": self.curve_resolution,
            "show_popup": self.show_popup,
            "show_trace": self.show_trace,
            "auto_copy": self.auto_copy,
            "auto_apply": self.auto_apply,
            "invert_wheel": self.invert_wheel,
            "notify_update": self.notify_update,
            "show_bg_image": self.show_bg_image,
            "bg_image_path": self.bg_image_path,
            "bg_image_opacity": from_f32(self.bg_image_opacity),
            "apply_button_height": self.apply_button_height,
            "enable_hotkeys": self.enable_hotkeys,
            "enable_animation": self.enable_animation,
            "word_wrap": self.word_wrap,
            "preset_apply_target": self.preset_apply_target.as_i32(),
        })
    }

    /// JSONにある項目だけを反映する。範囲外の数値は範囲内に収め、型の合わない値は無視する。
    pub fn apply_json(&mut self, values: &Value) {
        let set_bool = |key: &str, target: &mut bool| {
            if let Some(value) = values.get(key).and_then(Value::as_bool) {
                *target = value;
            }
        };
        set_bool("show_popup", &mut self.show_popup);
        set_bool("show_trace", &mut self.show_trace);
        set_bool("auto_copy", &mut self.auto_copy);
        set_bool("auto_apply", &mut self.auto_apply);
        set_bool("invert_wheel", &mut self.invert_wheel);
        set_bool("notify_update", &mut self.notify_update);
        set_bool("show_bg_image", &mut self.show_bg_image);
        set_bool("enable_hotkeys", &mut self.enable_hotkeys);
        set_bool("enable_animation", &mut self.enable_animation);
        set_bool("word_wrap", &mut self.word_wrap);

        let integer = |key: &str| values.get(key).and_then(as_i64);
        let float = |key: &str| values.get(key).and_then(as_f64);
        if let Some(value) = integer("language").and_then(Language::from_i64) {
            self.language = value;
        }
        if let Some(value) = integer("theme").and_then(Theme::from_i64) {
            self.theme = value;
        }
        if let Some(value) = integer("preset_apply_target").and_then(PresetApplyTarget::from_i64) {
            self.preset_apply_target = value;
        }
        if let Some(value) = integer("curve_color") {
            self.curve_color = value as u32 & 0xffffff;
        }
        if let Some(value) = integer("curve_resolution") {
            self.curve_resolution = value.clamp(100, 1000) as u32;
        }
        if let Some(value) = integer("apply_button_height") {
            self.apply_button_height = value.clamp(30, 200) as u32;
        }
        if let Some(value) = float("curve_thickness") {
            self.curve_thickness = ((value as f32 * 10.).round() * 0.1).clamp(0.1, 10.);
        }
        if let Some(value) = float("bg_image_opacity") {
            self.bg_image_opacity = (value as f32).clamp(0., 1.);
        }
        if let Some(value) = values.get("bg_image_path").and_then(Value::as_str) {
            self.bg_image_path = value.to_owned();
        }
    }
}

enum Widget {
    Checkbox,
    Slider { min: f64, max: f64, step: f64 },
    Combo(Vec<String>),
    Color,
    FilePath,
}

/// 環境設定ダイアログに並べる項目の定義(表示順)。
pub fn schema_json(strings: &Strings) -> Value {
    use StringId as Id;
    use Widget::{Checkbox, Color, Combo, FilePath, Slider};

    let text = |id: StringId| strings.get(id).to_owned();
    let slider = |min, max, step| Slider { min, max, step };
    let languages = [
        strings.get(Id::WordAutomatic),
        "日本語",
        "English",
        "Deutsch",
        "Bahasa Indonesia",
        "한국어",
        "简体中文",
    ];
    let general = Id::PreferencesCategoryGeneral;
    let appearance = Id::PreferencesCategoryAppearance;
    let behavior = Id::PreferencesCategoryBehavior;
    let editing = Id::PreferencesCategoryEditing;

    let items = [
        (
            "language",
            general,
            Id::PrefLabelLanguage,
            Combo(languages.map(str::to_owned).to_vec()),
        ),
        (
            "notify_update",
            general,
            Id::PrefLabelNotifyUpdate,
            Checkbox,
        ),
        (
            "theme",
            appearance,
            Id::PrefLabelTheme,
            Combo(vec![
                text(Id::ThemeSystem),
                text(Id::ThemeDark),
                text(Id::ThemeLight),
            ]),
        ),
        ("curve_color", appearance, Id::PrefLabelCurveColor, Color),
        (
            "curve_thickness",
            appearance,
            Id::PrefLabelCurveThickness,
            slider(0.1, 10., 0.1),
        ),
        (
            "curve_resolution",
            appearance,
            Id::PrefLabelCurveResolution,
            slider(100., 1000., 1.),
        ),
        (
            "show_bg_image",
            appearance,
            Id::PrefLabelShowBgImage,
            Checkbox,
        ),
        (
            "bg_image_path",
            appearance,
            Id::PrefLabelBgImagePath,
            FilePath,
        ),
        (
            "bg_image_opacity",
            appearance,
            Id::PrefLabelBgImageOpacity,
            slider(0., 1., 0.01),
        ),
        (
            "apply_button_height",
            appearance,
            Id::PrefLabelApplyButtonHeight,
            slider(30., 200., 1.),
        ),
        ("show_trace", appearance, Id::PrefLabelShowTrace, Checkbox),
        (
            "enable_animation",
            appearance,
            Id::PrefLabelEnableAnimation,
            Checkbox,
        ),
        ("show_popup", behavior, Id::PrefLabelShowPopup, Checkbox),
        (
            "enable_hotkeys",
            behavior,
            Id::PrefLabelEnableHotkeys,
            Checkbox,
        ),
        (
            "preset_apply_target",
            behavior,
            Id::PrefLabelPresetApplyTarget,
            Combo(vec![
                text(Id::PrefOptionPresetApplyNewId),
                text(Id::PrefOptionPresetApplyOverwrite),
            ]),
        ),
        ("invert_wheel", editing, Id::PrefLabelInvertWheel, Checkbox),
        ("auto_copy", editing, Id::PrefLabelAutoCopy, Checkbox),
        ("auto_apply", editing, Id::PrefLabelAutoApply, Checkbox),
        ("word_wrap", editing, Id::PrefLabelWordWrap, Checkbox),
    ];

    items
        .into_iter()
        .map(|(key, category, label, widget)| {
            let mut item = Map::new();
            item.insert("key".into(), key.into());
            item.insert("label".into(), strings.get(label).into());
            item.insert("category".into(), strings.get(category).into());
            let widget = match widget {
                Checkbox => "checkbox",
                Color => "color",
                FilePath => "filepath",
                Combo(options) => {
                    item.insert("options".into(), options.into());
                    "combo"
                }
                Slider { min, max, step } => {
                    item.insert("min".into(), min.into());
                    item.insert("max".into(), max.into());
                    item.insert("step".into(), step.into());
                    "slider"
                }
            };
            item.insert("widget".into(), widget.into());
            Value::Object(item)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let mut preferences = Preferences {
            language: Language::Korean,
            theme: Theme::Light,
            curve_color: 0x123456,
            curve_thickness: 2.3,
            bg_image_path: "C:\\画像\\背景.png".into(),
            word_wrap: true,
            ..Preferences::default()
        };
        let json = preferences.to_json();
        let expected = preferences.clone();
        preferences = Preferences::default();
        preferences.apply_json(&json);
        assert_eq!(preferences, expected);
    }

    #[test]
    fn invalid_values_are_clamped_or_ignored() {
        let mut preferences = Preferences::default();
        preferences.apply_json(&json!({
            "language": 100,
            "theme": "dark",
            "curve_resolution": 5,
            "curve_thickness": 100,
            "apply_button_height": 1.0e9,
        }));
        assert_eq!(preferences.language, Language::Automatic);
        assert_eq!(preferences.theme, Theme::Dark);
        assert_eq!(preferences.curve_resolution, 100);
        assert_eq!(preferences.curve_thickness, 10.);
        assert_eq!(preferences.apply_button_height, 200);
    }

    #[test]
    fn schema_covers_every_preference() {
        let strings = Strings::load(Language::English, Language::English);
        let schema = schema_json(&strings);
        let mut keys: Vec<&str> = schema
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["key"].as_str().unwrap())
            .collect();
        keys.sort_unstable();
        let values = Preferences::default().to_json();
        let expected: Vec<&String> = values.as_object().unwrap().keys().collect();
        assert_eq!(keys, expected);
    }

    #[test]
    fn color_is_converted_to_css() {
        assert_eq!(Preferences::default().curve_color_css(), "#88b0c4");
    }
}
