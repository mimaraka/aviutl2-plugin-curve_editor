//! 各ダイアログの内容。
//!
//! コントロールの配置は元のプラグインのリソースと同じ。
//! 元のプラグインで翻訳されていなかった文字列は、ここでも日本語のままにしている。

use std::cell::{Cell, RefCell};

use serde_json::Value;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{FW_BOLD, FW_NORMAL};
use windows::Win32::UI::Controls::{
    EM_SETLIMITTEXT, EM_SETSEL, NM_CLICK, NM_RETURN, NMHDR, NMLINK,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, EN_CHANGE, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LB_SETCURSEL, LB_SETITEMHEIGHT, LBN_SELCHANGE, PostMessageW,
};
use windows::core::w;

use super::dialog::{Dialog, Font, Handler, show};
use super::{host, menu, message_box, open_url, window};
use crate::app::{
    InputBox, MenuEntry, MenuKind, MessageKind, PLUGIN_NAME, PositionBox, REPOSITORY_URL, Rejected,
    View,
};
use crate::core::curve::FindCurve;
use crate::core::geom::Point;
use crate::core::id::CurveId;
use crate::core::modifier::{Modifier, ModifierKind};
use crate::core::preset::{Filter, ListSettings};
use crate::core::strings::StringId;
use crate::core::types::{SortBy, SortOrder};
use crate::core::version::Version;
use crate::template::{CANCEL, NO_ID, OK, Template};

const DEVELOPER: &str = "mimaraka";
const TRANSLATOR: &str = "Deepdive";

fn text(id: StringId) -> String {
    host().state.read(|state| state.strings.get(id).to_owned())
}

/// 入力欄の文字列をすべて選択し、すぐに書き換えられるようにする。
fn select_all(dialog: Dialog, id: u16) {
    dialog.focus(id);
    let item = Some(dialog.item(id));
    if let Err(error) = unsafe { PostMessageW(item, EM_SETSEL, WPARAM(0), LPARAM(-1)) } {
        log::warn!("failed to select the text: {error}");
    }
}

// 文字列の入力

const INPUT_TEXT: u16 = 100;
const INPUT_MAX_LENGTH: usize = 1024;

type SubmitText<'a> = &'a mut dyn FnMut(&str) -> Result<(), Rejected>;

struct InputDialog<'a> {
    initial: &'a str,
    submit: RefCell<SubmitText<'a>>,
}

pub fn input(owner: HWND, input: InputBox<'_>, submit: SubmitText<'_>) {
    let (ok, cancel) = (text(StringId::WordOK), text(StringId::WordCancel));
    let template = Template::new(input.caption, [231, 74])
        .default_button(&ok, OK, [119, 53, 50, 14])
        .button(&cancel, CANCEL, [173, 53, 50, 14])
        .edit(INPUT_TEXT, [7, 35, 217, 14])
        .label(input.prompt, NO_ID, [7, 7, 217, 26]);
    let handler = InputDialog {
        initial: input.text,
        submit: RefCell::new(submit),
    };
    show(owner, &template, &handler);
}

impl Handler for InputDialog<'_> {
    fn init(&self, dialog: Dialog) -> bool {
        dialog.send(INPUT_TEXT, EM_SETLIMITTEXT, INPUT_MAX_LENGTH, 0);
        dialog.set_text(INPUT_TEXT, self.initial);
        select_all(dialog, INPUT_TEXT);
        false
    }

    fn command(&self, dialog: Dialog, id: u16, _: u32) {
        match id {
            OK => {
                let result = (self.submit.borrow_mut())(&dialog.text(INPUT_TEXT));
                match result {
                    Ok(()) => dialog.close(),
                    Err(Rejected(Some(error))) => {
                        message_box(dialog.hwnd(), &error, MessageKind::Error);
                    }
                    Err(Rejected(None)) => {}
                }
            }
            CANCEL => dialog.close(),
            _ => {}
        }
    }
}

// 座標の入力

const POSITION_X: u16 = 100;
const POSITION_Y: u16 = 101;
const POSITION_MAX_LENGTH: usize = 64;

struct PositionDialog<'a> {
    initial: Point,
    enable_x: bool,
    submit: RefCell<&'a mut dyn FnMut(Point)>,
}

pub fn position(owner: HWND, input: PositionBox<'_>, submit: &mut dyn FnMut(Point)) {
    let (ok, cancel) = (text(StringId::WordOK), text(StringId::WordCancel));
    let template = Template::new(input.caption, [151, 58])
        .default_button(&ok, OK, [39, 37, 50, 14])
        .button(&cancel, CANCEL, [93, 37, 50, 14])
        .label("設定する座標を入力してください。", NO_ID, [7, 7, 107, 8])
        .edit(POSITION_X, [17, 17, 54, 14])
        .edit(POSITION_Y, [89, 17, 54, 14])
        .label("X:", NO_ID, [7, 19, 8, 8])
        .label("Y:", NO_ID, [78, 19, 8, 8]);
    let handler = PositionDialog {
        initial: input.pos,
        enable_x: input.enable_x,
        submit: RefCell::new(submit),
    };
    show(owner, &template, &handler);
}

/// 小数点以下4桁に丸める。`-0`は`0`にする。
fn format_coordinate(value: f64) -> String {
    ((value * 1e4).round() / 1e4 + 0.).to_string()
}

fn parse_coordinate(text: &str) -> Option<f64> {
    text.trim()
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite())
}

impl Handler for PositionDialog<'_> {
    fn init(&self, dialog: Dialog) -> bool {
        for (id, value) in [(POSITION_X, self.initial.x), (POSITION_Y, self.initial.y)] {
            dialog.send(id, EM_SETLIMITTEXT, POSITION_MAX_LENGTH, 0);
            dialog.set_text(id, &format_coordinate(value));
        }
        dialog.enable(POSITION_X, self.enable_x);
        select_all(
            dialog,
            if self.enable_x {
                POSITION_X
            } else {
                POSITION_Y
            },
        );
        false
    }

    fn command(&self, dialog: Dialog, id: u16, _: u32) {
        match id {
            OK => {
                let coordinate = |id| parse_coordinate(&dialog.text(id));
                if let (Some(x), Some(y)) = (coordinate(POSITION_X), coordinate(POSITION_Y)) {
                    (self.submit.borrow_mut())(Point::new(x, y));
                    dialog.close();
                } else {
                    let error = text(StringId::ErrorInvalidInput);
                    message_box(dialog.hwnd(), &error, MessageKind::Error);
                }
            }
            CANCEL => dialog.close(),
            _ => {}
        }
    }
}

// プラグインの情報

const ABOUT_TITLE: u16 = 100;

struct AboutDialog {
    title_font: RefCell<Option<Font>>,
}

pub fn about(owner: HWND) {
    let information = format!(
        "{} : {}\n\nDeveloped by {DEVELOPER}\nTranslated by {TRANSLATOR}",
        text(StringId::WordVersion),
        Version::current(),
    );
    let template = Template::new("", [261, 145])
        .default_button("OK", OK, [204, 124, 50, 14])
        .centered_label(PLUGIN_NAME, ABOUT_TITLE, [7, 7, 246, 35])
        .label(&information, NO_ID, [7, 48, 131, 36])
        .link(
            "<a href=\"https://github.com/mimaraka/aviutl-plugin-curve_editor?tab=MIT-1-ov-file#readme\">ライセンス</a>",
            101,
            [7, 86, 60, 10],
        )
        .link(
            "<a href=\"https://github.com/mimaraka/aviutl-plugin-curve_editor/blob/main/THIRD_PARTY_LICENSES.md\">サードパーティーライセンス</a>",
            102,
            [7, 95, 246, 10],
        )
        .link(
            "<a href=\"https://forms.gle/S1vazu2xgrzQwxUW6\">バグを報告</a>",
            103,
            [7, 104, 246, 10],
        )
        .link(
            "<a href=\"https://github.com/sponsors/mimaraka\">寄付</a>",
            104,
            [7, 113, 246, 10],
        );
    let handler = AboutDialog {
        title_font: RefCell::default(),
    };
    show(owner, &template, &handler);
}

impl Handler for AboutDialog {
    fn init(&self, dialog: Dialog) -> bool {
        let font = Font::new(w!("Yu Gothic UI"), dialog.scale(48), FW_BOLD.0 as i32);
        dialog.set_font(ABOUT_TITLE, &font);
        self.title_font.replace(Some(font));
        true
    }

    fn command(&self, dialog: Dialog, id: u16, _: u32) {
        if matches!(id, OK | CANCEL) {
            dialog.close();
        }
    }

    fn notify(&self, header: &NMHDR) {
        if matches!(header.code, NM_CLICK | NM_RETURN) {
            // この通知を送るのは`SysLink`だけなので、`NMLINK`の先頭が渡されている
            let link = unsafe { &*(&raw const *header).cast::<NMLINK>() };
            let url = &link.item.szUrl;
            let length = url.iter().position(|&c| c == 0).unwrap_or(url.len());
            open_url(&String::from_utf16_lossy(&url[..length]));
        }
    }
}

// モディファイア

const MODIFIER_LIST: u16 = 100;
const MODIFIER_ADD: u16 = 101;
const MODIFIER_EDIT: u16 = 102;
const MODIFIER_RENAME: u16 = 103;
const MODIFIER_UP: u16 = 104;
const MODIFIER_DOWN: u16 = 105;
const MODIFIER_REMOVE: u16 = 106;
const MODIFIER_BYPASS: u16 = 107;

struct ModifierDialog {
    curve: CurveId,
    previous: Vec<Modifier>,
    font: RefCell<Option<Font>>,
}

/// カーブのモディファイアを変更する。カーブがなくなっていれば何もしない。
fn edit_modifiers<R>(curve: CurveId, edit: impl FnOnce(&mut Vec<Modifier>) -> R) -> Option<R> {
    host().state.write(|state| {
        let mut curve = state.find_mut(curve)?;
        Some(edit(&mut curve.graph_mut()?.modifiers))
    })
}

fn update_curve_path() {
    window::post(View::Main, "UpdateCurvePath", Value::Null);
}

pub fn modifiers(owner: HWND, curve: CurveId) {
    let Some(previous) = edit_modifiers(curve, |modifiers| modifiers.clone()) else {
        return;
    };
    let template = Template::new("モディファイアの設定", [181, 174])
        .default_button("OK", OK, [71, 153, 50, 14])
        .button("キャンセル", CANCEL, [125, 153, 50, 14])
        .button("追加", MODIFIER_ADD, [123, 7, 50, 14])
        .button("編集", MODIFIER_EDIT, [123, 21, 50, 14])
        .button("上に移動", MODIFIER_UP, [123, 53, 50, 14])
        .button("下に移動", MODIFIER_DOWN, [123, 68, 50, 14])
        .button("削除", MODIFIER_REMOVE, [123, 86, 50, 14])
        .list_box(MODIFIER_LIST, [7, 7, 113, 143])
        .button("名前を変更", MODIFIER_RENAME, [123, 35, 50, 14])
        .check_box("バイパス", MODIFIER_BYPASS, [123, 104, 41, 10]);
    let handler = ModifierDialog {
        curve,
        previous,
        font: RefCell::default(),
    };
    show(owner, &template, &handler);
}

impl ModifierDialog {
    fn selected(&self, dialog: Dialog) -> Option<usize> {
        usize::try_from(dialog.send(MODIFIER_LIST, LB_GETCURSEL, 0, 0).0).ok()
    }

    /// 一覧を作り直す。
    fn update_list(&self, dialog: Dialog) {
        let names = edit_modifiers(self.curve, |modifiers| {
            modifiers
                .iter()
                .map(|modifier| modifier.name.clone())
                .collect::<Vec<_>>()
        });
        dialog.send(MODIFIER_LIST, LB_RESETCONTENT, 0, 0);
        for name in names.unwrap_or_default() {
            dialog.send_text(MODIFIER_LIST, LB_ADDSTRING, &name);
        }
    }

    /// 選択に合わせて、ボタンを押せるかどうかを変える。
    fn update_buttons(&self, dialog: Dialog) {
        let selected = self.selected(dialog);
        let (count, enabled) = edit_modifiers(self.curve, |modifiers| {
            let modifier = selected.and_then(|index| modifiers.get(index));
            (
                modifiers.len(),
                modifier.is_none_or(|modifier| modifier.enabled),
            )
        })
        .unwrap_or((0, true));
        for id in [
            MODIFIER_EDIT,
            MODIFIER_RENAME,
            MODIFIER_REMOVE,
            MODIFIER_BYPASS,
        ] {
            dialog.enable(id, selected.is_some());
        }
        dialog.enable(MODIFIER_UP, selected.is_some_and(|index| index != 0));
        dialog.enable(
            MODIFIER_DOWN,
            selected.is_some_and(|index| index + 1 != count),
        );
        dialog.set_checked(MODIFIER_BYPASS, !enabled);
    }

    fn add(&self, dialog: Dialog) {
        let kinds = ModifierKind::defaults();
        let items: Vec<_> = kinds
            .iter()
            .zip(1..)
            .map(|(kind, id)| MenuEntry {
                label: text(kind.label()),
                kind: MenuKind::String,
                enabled: true,
                checked: false,
                children: Vec::new(),
                id,
            })
            .collect();
        let Some(kind) = menu::popup(dialog.hwnd(), &items).and_then(|id| kinds.get(id - 1)) else {
            return;
        };
        let modifier = host()
            .state
            .read(|state| Modifier::new(kind.clone(), &state.strings));
        let last = edit_modifiers(self.curve, |modifiers| {
            modifiers.push(modifier);
            modifiers.len() - 1
        });
        self.update_list(dialog);
        if let Some(last) = last {
            dialog.send(MODIFIER_LIST, LB_SETCURSEL, last, 0);
        }
        self.update_buttons(dialog);
        update_curve_path();
    }

    fn remove(&self, dialog: Dialog, index: usize) {
        let warning = text(StringId::WarningRemoveModifier);
        if message_box(dialog.hwnd(), &warning, MessageKind::Warning) {
            edit_modifiers(self.curve, |modifiers| {
                if index < modifiers.len() {
                    modifiers.remove(index);
                }
            });
            self.update_list(dialog);
            self.update_buttons(dialog);
            update_curve_path();
        }
    }
}

impl Handler for ModifierDialog {
    fn init(&self, dialog: Dialog) -> bool {
        let font = Font::new(w!("MS Shell Dlg"), dialog.scale(14), FW_NORMAL.0 as i32);
        dialog.set_font(MODIFIER_LIST, &font);
        self.font.replace(Some(font));
        dialog.send(
            MODIFIER_LIST,
            LB_SETITEMHEIGHT,
            0,
            dialog.scale(16) as isize,
        );
        self.update_list(dialog);
        self.update_buttons(dialog);
        true
    }

    fn command(&self, dialog: Dialog, id: u16, notification: u32) {
        match id {
            OK => dialog.close(),
            CANCEL => {
                edit_modifiers(self.curve, |modifiers| modifiers.clone_from(&self.previous));
                update_curve_path();
                dialog.close();
            }
            MODIFIER_LIST if notification == LBN_SELCHANGE => self.update_buttons(dialog),
            MODIFIER_ADD => self.add(dialog),
            MODIFIER_EDIT => {
                if let Some(index) = self.selected(dialog) {
                    modifier(dialog.hwnd(), self.curve, index);
                }
            }
            MODIFIER_REMOVE => {
                if let Some(index) = self.selected(dialog) {
                    self.remove(dialog, index);
                }
            }
            MODIFIER_BYPASS => {
                if let Some(index) = self.selected(dialog) {
                    let enabled = !dialog.is_checked(MODIFIER_BYPASS);
                    edit_modifiers(self.curve, |modifiers| {
                        if let Some(modifier) = modifiers.get_mut(index) {
                            modifier.enabled = enabled;
                        }
                    });
                    update_curve_path();
                }
            }
            // 名前の変更と並べ替えは、元のプラグインでも実装されていない
            _ => {}
        }
    }
}

// モディファイアの値

const SEED: u16 = 100;
const SLIDER_START: u16 = 200;
const VALUE_START: u16 = 300;
const SEED_MAX_LENGTH: usize = 15;

/// スライダーで変更する値。
struct SliderValue {
    range: [u16; 2],
    /// スライダーの1目盛りあたりの値。
    step: f64,
    /// 値が0になる目盛り。
    origin: i32,
    decimals: usize,
    get: fn(&ModifierKind) -> f64,
    set: fn(&mut ModifierKind, f64),
}

impl SliderValue {
    fn position(&self, kind: &ModifierKind) -> i32 {
        ((self.get)(kind) / self.step).round() as i32 + self.origin
    }

    fn value(&self, position: i32) -> f64 {
        f64::from(position - self.origin) * self.step
    }

    fn format(&self, position: i32) -> String {
        format!("{:.*}", self.decimals, self.value(position))
    }
}

/// 対象のモディファイアが該当の値を持つ場合だけ読み書きする関数の組。
macro_rules! field {
    ($field:ident as $type:ty, $($kind:ident)|+) => {
        (
            |kind| match kind {
                $(ModifierKind::$kind { $field, .. } => f64::from(*$field),)+
                _ => 0.,
            },
            |kind, value| match kind {
                $(ModifierKind::$kind { $field, .. } => *$field = value as $type,)+
                _ => {}
            },
        )
    };
}

/// ダイアログの上から並んだ順の値。
fn slider_values(kind: &ModifierKind) -> Vec<SliderValue> {
    type Field = (fn(&ModifierKind) -> f64, fn(&mut ModifierKind, f64));
    let slider = |(get, set): Field, range, step, origin, decimals| SliderValue {
        range,
        step,
        origin,
        decimals,
        get,
        set,
    };
    let amplitude: Field = field!(amplitude as f64, Noise | SineWave | SquareWave);
    let frequency: Field = field!(frequency as f64, Noise | SineWave | SquareWave);
    let phase: Field = field!(phase as f64, Noise | SineWave | SquareWave);
    let waves = [
        slider(amplitude, [0, 1000], 0.01, 0, 2),
        slider(frequency, [1, 1000], 0.1, 0, 1),
        slider(phase, [0, 2000], 0.01, 1000, 2),
    ];
    match kind {
        ModifierKind::Discretization { .. } => {
            let sampling: Field = field!(sampling_resolution as u32, Discretization);
            let quantization: Field = field!(quantization_resolution as u32, Discretization);
            vec![
                slider(sampling, [0, 100], 1., 0, 0),
                slider(quantization, [0, 100], 1., 0, 0),
            ]
        }
        ModifierKind::Noise { .. } => {
            let octaves: Field = field!(octaves as i32, Noise);
            let decay_sharpness: Field = field!(decay_sharpness as f64, Noise);
            let mut values = Vec::from(waves);
            values.push(slider(octaves, [1, 20], 1., 0, 0));
            values.push(slider(decay_sharpness, [0, 1000], 0.1, 0, 1));
            values
        }
        ModifierKind::SineWave { .. } | ModifierKind::SquareWave { .. } => Vec::from(waves),
    }
}

struct ModifierValueDialog {
    curve: CurveId,
    index: usize,
    previous: ModifierKind,
    values: Vec<SliderValue>,
    /// 初期値を表示している間は、変更の通知を無視する。
    ready: Cell<bool>,
}

/// 1つのモディファイアの値を編集するダイアログ。変更はすぐにグラフに反映される。
fn modifier(owner: HWND, curve: CurveId, index: usize) {
    let kind = edit_modifiers(curve, |modifiers| Some(modifiers.get(index)?.kind.clone()));
    let Some(kind) = kind.flatten() else {
        return;
    };
    let template = match kind {
        ModifierKind::Discretization { .. } => Template::new("離散化", [137, 119])
            .default_button("OK", OK, [26, 97, 50, 15])
            .slider(SLIDER_START, [7, 29, 96, 13])
            .group_box("標本化", [7, 7, 123, 40])
            .button("キャンセル", CANCEL, [80, 97, 50, 15])
            .group_box("量子化", [7, 52, 123, 40])
            .label("解像度 (0で標本化なし)", NO_ID, [9, 19, 85, 8])
            .label("解像度 (0で量子化なし)", NO_ID, [9, 64, 85, 8])
            .label("0", VALUE_START, [108, 30, 22, 8])
            .label("0", VALUE_START + 1, [108, 74, 22, 8])
            .slider(SLIDER_START + 1, [7, 74, 96, 13]),
        ModifierKind::Noise { .. } => {
            let mut template = Template::new("ノイズ", [137, 164])
                .default_button("OK", OK, [19, 142, 50, 15])
                .button("キャンセル", CANCEL, [80, 142, 50, 15])
                .label("シード", NO_ID, [8, 9, 20, 8])
                .number_edit(SEED, [72, 7, 58, 14]);
            // キーボードで移動する順番に並べる。位相と複雑度は、画面の順番と逆になっている
            for (value, label, slider_y) in [
                (0, "振幅", 33),
                (1, "振動数", 57),
                (3, "複雑度", 103),
                (2, "位相", 79),
                (4, "減衰の鋭さ", 125),
            ] {
                template = template
                    .slider(SLIDER_START + value, [7, slider_y, 96, 13])
                    .label(label, NO_ID, [9, slider_y - 10, 85, 8])
                    .label("0", VALUE_START + value, [108, slider_y + 1, 22, 8]);
            }
            template
        }
        ModifierKind::SineWave { .. } | ModifierKind::SquareWave { .. } => {
            let caption = match kind {
                ModifierKind::SineWave { .. } => "正弦波",
                _ => "矩形波",
            };
            let mut template = Template::new(caption, [137, 106])
                .default_button("OK", OK, [19, 84, 50, 15])
                .button("キャンセル", CANCEL, [80, 84, 50, 15]);
            for (value, label, slider_y) in [(0, "振幅", 17), (1, "振動数", 41), (2, "位相", 63)]
            {
                template = template
                    .slider(SLIDER_START + value, [7, slider_y, 96, 13])
                    .label(label, NO_ID, [9, slider_y - 10, 85, 8])
                    .label("0", VALUE_START + value, [108, slider_y + 1, 22, 8]);
            }
            template
        }
    };
    let handler = ModifierValueDialog {
        curve,
        index,
        values: slider_values(&kind),
        previous: kind,
        ready: Cell::new(false),
    };
    show(owner, &template, &handler);
}

impl ModifierValueDialog {
    fn edit(&self, edit: impl FnOnce(&mut ModifierKind)) {
        edit_modifiers(self.curve, |modifiers| {
            if let Some(modifier) = modifiers.get_mut(self.index) {
                edit(&mut modifier.kind);
            }
        });
        update_curve_path();
    }

    fn sliders(&self) -> impl Iterator<Item = (u16, &SliderValue)> {
        (0..).zip(&self.values)
    }
}

impl Handler for ModifierValueDialog {
    fn init(&self, dialog: Dialog) -> bool {
        if let ModifierKind::Noise { seed, .. } = self.previous {
            dialog.send(SEED, EM_SETLIMITTEXT, SEED_MAX_LENGTH, 0);
            dialog.set_text(SEED, &(seed as u32).to_string());
        }
        for (index, value) in self.sliders() {
            dialog.set_slider(
                SLIDER_START + index,
                value.range,
                value.position(&self.previous),
            );
            let position = dialog.slider(SLIDER_START + index);
            dialog.set_text(VALUE_START + index, &value.format(position));
        }
        self.ready.set(true);
        true
    }

    fn command(&self, dialog: Dialog, id: u16, notification: u32) {
        match id {
            OK => dialog.close(),
            CANCEL => {
                self.edit(|kind| kind.clone_from(&self.previous));
                dialog.close();
            }
            SEED if notification == EN_CHANGE && self.ready.get() => {
                if let Ok(value) = dialog.text(SEED).parse::<u32>() {
                    self.edit(|kind| {
                        if let ModifierKind::Noise { seed, .. } = kind {
                            *seed = value as i32;
                        }
                    });
                }
            }
            _ => {}
        }
    }

    fn scroll(&self, dialog: Dialog, slider: HWND) {
        let moved = self
            .sliders()
            .find(|(index, _)| dialog.item(SLIDER_START + index) == slider);
        if let Some((index, value)) = moved {
            let position = dialog.slider(SLIDER_START + index);
            dialog.set_text(VALUE_START + index, &value.format(position));
            self.edit(|kind| (value.set)(kind, value.value(position)));
        }
    }
}

// プリセットの一覧の設定

const SORT_BY: u16 = 100;
const SORT_ASCENDING: u16 = 101;
const SORT_DESCENDING: u16 = 102;
const FILTER_NORMAL: u16 = 103;
const FILTER_VALUE: u16 = 104;
const FILTER_BEZIER: u16 = 105;
const FILTER_ELASTIC: u16 = 106;
const FILTER_BOUNCE: u16 = 107;
const FILTER_SCRIPT: u16 = 108;
const RESET: u16 = 109;

struct PresetListDialog;

pub fn preset_list(owner: HWND) {
    let [ok, cancel, reset, ascending, descending] = [
        StringId::WordOK,
        StringId::WordCancel,
        StringId::LabelReset,
        StringId::SortOrderAsc,
        StringId::SortOrderDesc,
    ]
    .map(text);
    let [normal, value, bezier, elastic, bounce, script] = [
        StringId::CurveTypeNormal,
        StringId::CurveTypeValue,
        StringId::CurveTypeBezier,
        StringId::CurveTypeElastic,
        StringId::CurveTypeBounce,
        StringId::CurveTypeScript,
    ]
    .map(text);
    let template = Template::new("リストの設定", [189, 138])
        .default_button(&ok, OK, [79, 116, 50, 14])
        .button(&cancel, CANCEL, [133, 116, 50, 14])
        .group_box("並べ替え", [7, 7, 176, 33])
        .combo_box(SORT_BY, [7, 20, 72, 77])
        .radio_button(&ascending, SORT_ASCENDING, [85, 21, 45, 10])
        .radio_button(&descending, SORT_DESCENDING, [132, 21, 51, 10])
        .group_box("フィルタ", [7, 45, 176, 52])
        .check_box(&normal, FILTER_NORMAL, [7, 64, 31, 10])
        .label("タイプ", NO_ID, [7, 54, 17, 8])
        .check_box(&value, FILTER_VALUE, [63, 64, 39, 10])
        .check_box(&bezier, FILTER_BEZIER, [126, 64, 33, 10])
        .check_box(&elastic, FILTER_ELASTIC, [7, 74, 31, 10])
        .check_box(&bounce, FILTER_BOUNCE, [63, 75, 40, 10])
        .check_box(&script, FILTER_SCRIPT, [126, 75, 42, 10])
        .button(&reset, RESET, [7, 98, 93, 14]);
    show(owner, &template, &PresetListDialog);
}

impl PresetListDialog {
    fn load(&self, dialog: Dialog) {
        let ListSettings {
            sort_by,
            sort_order,
            filter,
        } = host().state.read(|state| state.presets.list);
        dialog.send(SORT_BY, CB_SETCURSEL, sort_by.as_i32() as usize, 0);
        dialog.set_checked(SORT_ASCENDING, sort_order == SortOrder::Asc);
        dialog.set_checked(SORT_DESCENDING, sort_order == SortOrder::Desc);
        dialog.set_checked(FILTER_NORMAL, filter.normal);
        dialog.set_checked(FILTER_VALUE, filter.value);
        dialog.set_checked(FILTER_BEZIER, filter.bezier);
        dialog.set_checked(FILTER_ELASTIC, filter.elastic);
        dialog.set_checked(FILTER_BOUNCE, filter.bounce);
        dialog.set_checked(FILTER_SCRIPT, filter.script);
    }

    fn save(&self, dialog: Dialog) {
        let sort_by = SortBy::from_i64(dialog.send(SORT_BY, CB_GETCURSEL, 0, 0).0 as i64);
        let sort_order = if dialog.is_checked(SORT_ASCENDING) {
            SortOrder::Asc
        } else {
            SortOrder::Desc
        };
        let filter = Filter {
            normal: dialog.is_checked(FILTER_NORMAL),
            value: dialog.is_checked(FILTER_VALUE),
            bezier: dialog.is_checked(FILTER_BEZIER),
            elastic: dialog.is_checked(FILTER_ELASTIC),
            bounce: dialog.is_checked(FILTER_BOUNCE),
            script: dialog.is_checked(FILTER_SCRIPT),
        };
        host().state.write(|state| {
            let list = &mut state.presets.list;
            *list = ListSettings {
                // 並べ替えの欄に一覧にない文字が入力されていたら、変更しない
                sort_by: sort_by.unwrap_or(list.sort_by),
                sort_order,
                filter,
            };
        });
    }
}

impl Handler for PresetListDialog {
    fn init(&self, dialog: Dialog) -> bool {
        for id in [
            StringId::SortByNone,
            StringId::SortByName,
            StringId::SortByDate,
        ] {
            dialog.send_text(SORT_BY, CB_ADDSTRING, &text(id));
        }
        self.load(dialog);
        true
    }

    fn command(&self, dialog: Dialog, id: u16, _: u32) {
        match id {
            OK => {
                self.save(dialog);
                dialog.close();
            }
            CANCEL => dialog.close(),
            RESET => {
                let warning = text(StringId::WarningResetPreferences);
                if message_box(dialog.hwnd(), &warning, MessageKind::Warning) {
                    host()
                        .state
                        .write(|state| state.presets.list = ListSettings::default());
                    self.load(dialog);
                }
            }
            _ => {}
        }
    }
}

// アップデートの通知

const RELEASE_NOTES: u16 = 100;
const DO_NOT_SHOW_AGAIN: u16 = 101;

struct UpdateDialog {
    notes: String,
}

pub fn update(owner: HWND) {
    let Some(release) = host().state.read(|state| state.update.clone()) else {
        return;
    };
    let versions = format!(
        "{}:\t{}  →  {}",
        text(StringId::WordVersion),
        Version::current(),
        release.version,
    );
    let template = Template::new(PLUGIN_NAME, [261, 150])
        .default_button("OK", OK, [150, 129, 50, 14])
        .button("キャンセル", CANCEL, [204, 129, 50, 14])
        .read_only_text(RELEASE_NOTES, [7, 46, 246, 69])
        .label(
            "アップデートが利用可能です。ダウンロードページに移動しますか？",
            NO_ID,
            [7, 7, 216, 8],
        )
        .check_box("次回から表示しない", DO_NOT_SHOW_AGAIN, [7, 117, 79, 10])
        .label(&versions, NO_ID, [7, 20, 247, 8])
        .label("リリースノート", NO_ID, [7, 36, 40, 8]);
    let handler = UpdateDialog {
        // 入力欄の改行はCRLFでなければならない
        notes: release.notes.replace("\r\n", "\n").replace('\n', "\r\n"),
    };
    show(owner, &template, &handler);
}

impl Handler for UpdateDialog {
    fn init(&self, dialog: Dialog) -> bool {
        dialog.set_text(RELEASE_NOTES, &self.notes);
        let notify = host()
            .state
            .read(|state| state.config.preferences.notify_update);
        dialog.set_checked(DO_NOT_SHOW_AGAIN, !notify);
        true
    }

    fn command(&self, dialog: Dialog, id: u16, _: u32) {
        if !matches!(id, OK | CANCEL) {
            return;
        }
        let notify = !dialog.is_checked(DO_NOT_SHOW_AGAIN);
        host()
            .state
            .write(|state| state.config.preferences.notify_update = notify);
        if id == OK {
            open_url(&format!("{REPOSITORY_URL}/releases/latest"));
        }
        dialog.close();
    }
}
