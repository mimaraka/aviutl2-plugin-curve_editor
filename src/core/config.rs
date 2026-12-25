//! 設定ファイル(`config.json`)に保存する状態。

use serde_json::{Value, json};

use super::json::{as_i64, get_bool, get_f64, get_i32};
use super::preferences::Preferences;
use super::types::{ApplyMode, EditMode, LayoutMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

/// 整数値で表すカーブのコード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurveCodes {
    pub bezier: i32,
    pub elastic: i32,
    pub bounce: i32,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub preferences: Preferences,
    pub edit_mode: EditMode,
    pub layout_mode: LayoutMode,
    apply_modes: [ApplyMode; EditMode::ALL.len()],
    /// 起動時に復元するカーブ。
    pub curve_codes: CurveCodes,
    pub show_x_label: bool,
    pub show_y_label: bool,
    /// ハンドルの表示。元のプラグインと同じく、保存はしない。
    pub show_handle: bool,
    pub show_library: bool,
    pub show_velocity_graph: bool,
    pub align_handle: bool,
    pub separator_pos: f64,
    pub preset_size: i32,
    pub preset_simple_view: bool,
    pub select_window_size: WindowSize,
    pub select_idx_window_size: WindowSize,
    pub preferences_window_size: WindowSize,
}

impl Default for Config {
    fn default() -> Self {
        let mut config = Self {
            preferences: Preferences::default(),
            edit_mode: EditMode::Normal,
            layout_mode: LayoutMode::Horizontal,
            apply_modes: [ApplyMode::Normal; EditMode::ALL.len()],
            curve_codes: CurveCodes {
                bezier: 145674282,
                elastic: 2554290,
                bounce: 10612242,
            },
            show_x_label: false,
            show_y_label: true,
            show_handle: true,
            show_library: true,
            show_velocity_graph: false,
            align_handle: true,
            separator_pos: 0.56,
            preset_size: 64,
            preset_simple_view: false,
            select_window_size: WindowSize {
                width: 300,
                height: 450,
            },
            select_idx_window_size: WindowSize {
                width: 300,
                height: 450,
            },
            preferences_window_size: WindowSize {
                width: 600,
                height: 500,
            },
        };
        config.set_apply_mode(EditMode::Value, ApplyMode::IgnoreMidPoint);
        config.set_apply_mode(EditMode::Script, ApplyMode::IgnoreMidPoint);
        config
    }
}

impl Config {
    pub fn apply_mode(&self, edit_mode: EditMode) -> ApplyMode {
        self.apply_modes[edit_mode as usize]
    }

    pub fn set_apply_mode(&mut self, edit_mode: EditMode, apply_mode: ApplyMode) {
        self.apply_modes[edit_mode as usize] = apply_mode;
    }

    pub fn set_separator_pos(&mut self, value: f64) {
        if value.is_finite() {
            self.separator_pos = value.clamp(0., 1.);
        }
    }

    pub fn set_preset_size(&mut self, value: i32) {
        self.preset_size = value.clamp(20, 200);
    }

    /// `codes`は、保存する時点で編集中のカーブのコード。
    pub fn to_json(&self, codes: CurveCodes, preset_list: Value) -> Value {
        json!({
            "preferences": self.preferences.to_json(),
            "preset_list_config": preset_list,
            "edit_mode": self.edit_mode.as_i32(),
            "layout_mode": self.layout_mode.as_i32(),
            "apply_mode": self.apply_modes.map(ApplyMode::as_i32),
            "curve_code_bezier": codes.bezier,
            "curve_code_elastic": codes.elastic,
            "curve_code_bounce": codes.bounce,
            "show_library": self.show_library,
            "show_x_label": self.show_x_label,
            "show_y_label": self.show_y_label,
            "show_velocity_graph": self.show_velocity_graph,
            "align_handle": self.align_handle,
            "separator_pos": self.separator_pos,
            "preset_size": self.preset_size,
            "preset_simple_view": self.preset_simple_view,
            "select_window_width": self.select_window_size.width,
            "select_window_height": self.select_window_size.height,
            "select_idx_window_width": self.select_idx_window_size.width,
            "select_idx_window_height": self.select_idx_window_size.height,
            "preferences_window_width": self.preferences_window_size.width,
            "preferences_window_height": self.preferences_window_size.height,
        })
    }

    /// 読み取れない項目は既定値のままにする。
    pub fn from_json(data: &Value) -> Self {
        let mut config = Self::default();
        if let Some(preferences) = data.get("preferences") {
            config.preferences.apply_json(preferences);
        }
        let integer = |key: &str| data.get(key).and_then(as_i64);
        if let Some(mode) = integer("edit_mode").and_then(EditMode::from_i64) {
            config.edit_mode = mode;
        }
        if let Some(mode) = integer("layout_mode").and_then(LayoutMode::from_i64) {
            config.layout_mode = mode;
        }
        if let Some(modes) = data.get("apply_mode").and_then(Value::as_array) {
            for (target, mode) in config.apply_modes.iter_mut().zip(modes) {
                if let Some(mode) = as_i64(mode).and_then(ApplyMode::from_i64) {
                    *target = mode;
                }
            }
        }
        for (key, target) in [
            ("curve_code_bezier", &mut config.curve_codes.bezier),
            ("curve_code_elastic", &mut config.curve_codes.elastic),
            ("curve_code_bounce", &mut config.curve_codes.bounce),
        ] {
            if let Some(code) = get_i32(data, key) {
                *target = code;
            }
        }
        for (key, target) in [
            ("show_library", &mut config.show_library),
            ("show_x_label", &mut config.show_x_label),
            ("show_y_label", &mut config.show_y_label),
            ("show_velocity_graph", &mut config.show_velocity_graph),
            ("align_handle", &mut config.align_handle),
            ("preset_simple_view", &mut config.preset_simple_view),
        ] {
            if let Some(value) = get_bool(data, key) {
                *target = value;
            }
        }
        if let Some(value) = get_f64(data, "separator_pos") {
            config.set_separator_pos(value);
        }
        if let Some(value) = get_i32(data, "preset_size") {
            config.set_preset_size(value);
        }
        for (key, size) in [
            ("select_window", &mut config.select_window_size),
            ("select_idx_window", &mut config.select_idx_window_size),
            ("preferences_window", &mut config.preferences_window_size),
        ] {
            let length = |name: &str| {
                integer(&format!("{key}_{name}")).and_then(|value| u32::try_from(value).ok())
            };
            if let Some(width) = length("width") {
                size.width = width;
            }
            if let Some(height) = length("height") {
                size.height = height;
            }
        }
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let mut config = Config {
            edit_mode: EditMode::Bounce,
            layout_mode: LayoutMode::Vertical,
            show_library: false,
            separator_pos: 0.25,
            ..Config::default()
        };
        config.set_apply_mode(EditMode::Bezier, ApplyMode::Interpolate);
        config.preferences_window_size.width = 777;
        let codes = CurveCodes {
            bezier: 1,
            elastic: 2,
            bounce: 3,
        };
        let json = config.to_json(codes, json!({}));
        let loaded = Config::from_json(&json);
        assert_eq!(loaded.curve_codes, codes);
        assert_eq!(loaded.to_json(codes, json!({})), json);
        assert_eq!(loaded.apply_mode(EditMode::Bezier), ApplyMode::Interpolate);
        assert_eq!(
            loaded.apply_mode(EditMode::Script),
            ApplyMode::IgnoreMidPoint
        );
    }

    #[test]
    fn broken_items_keep_the_defaults() {
        let config = Config::from_json(&json!({
            "edit_mode": 99,
            "apply_mode": 1,
            "separator_pos": "x",
            "preset_size": 1000,
        }));
        assert_eq!(config.edit_mode, EditMode::Normal);
        assert_eq!(config.separator_pos, 0.56);
        assert_eq!(config.preset_size, 200);
    }
}
