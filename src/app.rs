//! WebUIから送られるメッセージの処理。
//!
//! メニューやダイアログの表示などOSに依存する操作は、[`Shell`]を通して行う。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::bridge::{
    ElasticHandle, bounce_handle, elastic_handle, reverse, set_bounce_handle, set_elastic_handle,
};
use crate::core::curve::normal::NormalCurve;
use crate::core::curve::segment::{
    HandleSide, MoveContext, Segment, begin_move_anchor, end_move_anchor, move_anchor, move_handle,
    neighbor,
};
use crate::core::curve::{Curve, CurveMut, CurveRef, FindCurve};
use crate::core::geom::Point;
use crate::core::id::CurveId;
use crate::core::json::{get_bool, get_f64, get_str, get_u32};
use crate::core::preset::{COLLECTION_DEFAULT, Presets};
use crate::core::strings::StringId;
use crate::core::track::{EffectTracks, Movement, Selection, Track, TrackTarget};
use crate::core::types::{EditMode, LayoutMode, PresetApplyTarget, SegmentType};
use crate::state::{SharedState, State, write_file};

pub const PLUGIN_NAME: &str = "Curve Editor";
pub const REPOSITORY_URL: &str = "https://github.com/mimaraka/aviutl2-plugin-curve_editor";
/// 使い方の説明。操作方法が同じなので、元のプラグインのものを案内する。
pub const HELP_URL: &str = "https://github.com/mimaraka/aviutl-plugin-curve_editor/wiki";
/// コレクションのファイルの拡張子。
pub const COLLECTION_EXTENSION: &str = "cecl";

/// WebUIを表示するウィンドウ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Main,
    SelectIdx,
    Preferences,
}

impl View {
    /// WebUIのページの名前。
    fn page(self) -> &'static str {
        match self {
            View::Main => "MainPanel",
            View::SelectIdx => "CurveIdxSelector",
            View::Preferences => "PreferencesDialog",
        }
    }
}

/// WebUIに送るメッセージ。`options`はオブジェクトか`null`。
pub fn message(command: &str, mut options: Value) -> Value {
    if options.is_null() {
        options = json!({});
    }
    options["command"] = command.into();
    options
}

/// ページの読み込みが終わったWebUIに送る、表示を始めるためのメッセージ。
pub fn initial_messages(state: &State, view: View) -> [Value; 2] {
    [
        message(
            "LoadStringTable",
            json!({ "stringTable": state.strings.to_json() }),
        ),
        message(
            "InitComponent",
            json!({ "page": view.page(), "isUpdateAvailable": state.update.is_some() }),
        ),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Error,
    Information,
    /// 「OK」と「キャンセル」を選べる警告。
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    String,
    Radio,
    Separator,
}

/// メニューの1項目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub label: String,
    pub kind: MenuKind,
    pub enabled: bool,
    pub checked: bool,
    pub children: Vec<MenuEntry>,
    /// 選択されたときに[`Shell::popup_menu`]が返す番号。1から始まる。
    pub id: usize,
}

/// 文字列の入力ダイアログ。
#[derive(Debug, Clone, Copy)]
pub struct InputBox<'a> {
    pub prompt: &'a str,
    pub caption: &'a str,
    pub text: &'a str,
}

/// 入力された内容を受け付けず、ダイアログを開いたままにする。文字列があればエラーとして表示する。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected(pub Option<String>);

/// 座標の入力ダイアログ。
#[derive(Debug, Clone, Copy)]
pub struct PositionBox<'a> {
    pub caption: &'a str,
    pub pos: Point,
    /// X座標を変更できるか。
    pub enable_x: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct FileFilter<'a> {
    pub title: &'a str,
    pub name: &'a str,
    /// `*.txt;*.md`のような形式。
    pub pattern: &'a str,
}

/// コレクションの書き出し先。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportTarget {
    pub path: PathBuf,
    pub omit_date: bool,
    pub indent: bool,
}

/// OSとウィンドウの機能。メッセージを送ってきたWebUIのウィンドウごとに用意する。
///
/// モーダルなダイアログは、閉じるまで呼び出し元に戻らない。
/// その間もWebUIは動作するため、状態のロックを保持したまま呼び出してはいけない。
pub trait Shell {
    /// `view`のWebUIにメッセージを送る。
    fn post(&self, view: View, command: &str, options: Value);
    /// メッセージを送ってきたウィンドウ。
    fn view(&self) -> View;
    fn popup_menu(&self, items: &[MenuEntry]) -> Option<usize>;
    /// 「OK」が選ばれたら`true`を返す。
    fn message_box(&self, text: &str, kind: MessageKind) -> bool;
    fn input_box(&self, input: InputBox<'_>, submit: &mut dyn FnMut(&str) -> Result<(), Rejected>);
    fn position_box(&self, input: PositionBox<'_>, submit: &mut dyn FnMut(Point));
    fn modifier_dialog(&self, curve: CurveId);
    fn preset_list_dialog(&self);
    fn about_dialog(&self);
    fn update_dialog(&self);
    fn copy_text(&self, text: &str) -> bool;
    fn open_url(&self, url: &str);
    fn choose_collection_to_import(&self, filter: FileFilter<'_>) -> Option<PathBuf>;
    fn choose_export_target(
        &self,
        filter: FileFilter<'_>,
        omit_date_label: &str,
        indent_label: &str,
    ) -> Option<ExportTarget>;
    fn choose_image(&self, filter: FileFilter<'_>) -> Option<String>;
    /// `initial`と戻り値は、WindowsのCOLORREFと同じ形式。
    fn choose_color(&self, initial: u32) -> Option<u32>;
    /// ウィンドウを開く。既に開いていれば前面に出す。
    fn open_view(&self, view: View);
    /// メッセージを送ってきたWebUIで、キーボードの入力を受け取れるようにする。
    fn focus(&self);
    /// メッセージを送ってきたウィンドウを閉じる。
    fn close(&self);
    fn reload(&self);
    /// テーマの変更をすべてのWebUIに反映する。
    fn update_color_scheme(&self);
    /// 選択中のオブジェクトのトラックバーを調べる。オブジェクトが選択されていなければ`None`を返す。
    fn selected_tracks(&self) -> Option<Selection>;
    /// トラックバーの移動方法を変更する。1つも変更できなければ`false`を返す。
    fn set_movement(&self, target: TrackTarget, movement: Movement) -> bool;
    /// カーブの変更をAviUtl2のプレビューに反映する。
    fn redraw_preview(&self);
    fn save_config(&self);
}

/// 選択されたときの処理を持つメニューの項目。
struct Item<'a> {
    label: String,
    kind: MenuKind,
    enabled: bool,
    checked: bool,
    children: Vec<Item<'a>>,
    action: Option<Box<dyn FnOnce() + 'a>>,
}

impl<'a> Item<'a> {
    fn new(label: String, action: impl FnOnce() + 'a) -> Self {
        Self {
            label,
            kind: MenuKind::String,
            enabled: true,
            checked: false,
            children: Vec::new(),
            action: Some(Box::new(action)),
        }
    }

    fn submenu(label: String, children: Vec<Item<'a>>) -> Self {
        Self {
            children,
            action: None,
            ..Self::new(label, || {})
        }
    }

    fn separator() -> Self {
        Self {
            kind: MenuKind::Separator,
            action: None,
            ..Self::new(String::new(), || {})
        }
    }

    fn radio(self) -> Self {
        Self {
            kind: MenuKind::Radio,
            ..self
        }
    }

    fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    fn checked(self, checked: bool) -> Self {
        Self { checked, ..self }
    }
}

type Action<'a> = Option<Box<dyn FnOnce() + 'a>>;

/// メッセージ1件の処理。
#[derive(Clone, Copy)]
struct Handler<'a> {
    state: &'a SharedState,
    shell: &'a dyn Shell,
}

/// WebUIからのメッセージを処理する。知らないメッセージや、必要な値が欠けたメッセージは無視する。
pub fn handle_message(state: &SharedState, shell: &dyn Shell, message: &Value) {
    let handler = Handler { state, shell };
    if handler.dispatch(message).is_none() {
        log::warn!("unhandled message: {message}");
    }
}

impl<'a> Handler<'a> {
    fn dispatch(&self, message: &Value) -> Option<()> {
        let id = |key: &str| get_u32(message, key);
        match get_str(message, "command")? {
            "ButtonCopy" => self.button_copy(),
            "ButtonCurveCode" => self.button_curve_code(),
            "ButtonSave" => self.button_save(),
            "ButtonClear" => self.button_clear(),
            "ButtonOthers" => self.button_others(),
            "ButtonIdx" => self.shell.open_view(View::SelectIdx),
            "ButtonParam" => self.button_param(id("curveId")?),
            "ContextMenuIdx" => self.context_menu_idx(),
            "ContextMenuGraph" => {
                let mode = EditMode::from_i64(message.get("mode")?.as_i64()?)?;
                self.context_menu_graph(mode, id("curveId")?);
            }
            "ContextMenuSegment" => self.context_menu_segment(id("curveId")?, id("segmentId")?),
            "ContextMenuBezierHandle" => {
                let side = match get_str(message, "handleType")? {
                    "right" => HandleSide::Right,
                    _ => HandleSide::Left,
                };
                let scale = Point::new(get_f64(message, "scaleX")?, get_f64(message, "scaleY")?);
                self.context_menu_bezier_handle(id("curveId")?, id("parentCurveId")?, side, scale);
            }
            "ContextMenuElasticHandle" => {
                let handle = match get_str(message, "handleType")? {
                    "freqDecay" => ElasticHandle::FreqDecay,
                    "ampRight" => ElasticHandle::AmpRight,
                    _ => ElasticHandle::AmpLeft,
                };
                self.context_menu_elastic_handle(id("curveId")?, handle);
            }
            "ContextMenuBounceHandle" => self.context_menu_bounce_handle(id("curveId")?),
            "ContextMenuPreset" => self.context_menu_preset(),
            "ContextMenuPresetItem" => self.context_menu_preset_item(id("curveId")?),
            "JumpToIdx" => {
                let index = id("idx")? as usize;
                self.state.write(|state| {
                    state.editor.set_index(state.config.edit_mode, index);
                });
                self.shell.post(View::Main, "UpdateEditor", Value::Null);
                self.shell.close();
            }
            "ButtonCollectionAdd" => self.button_collection_add(),
            "ButtonCollection" => self.button_collection(),
            "ButtonPresetListSetting" => {
                self.shell.preset_list_dialog();
                self.send("UpdatePresets");
            }
            "ButtonApply" => self.show_apply_popup(None),
            "ApplyToTrack" => {
                let target = TrackTarget::from_json(message.get("target")?)?;
                self.apply_to_track(id("curveId"), target);
            }
            "OnCurveEdit" => self.on_curve_edit(id("curveId")?),
            "ApplyPreset" => self.apply_preset(id("curveId")?),
            "PreferencesApply" => self.apply_preferences(message),
            "PreferencesOk" => {
                self.apply_preferences(message);
                self.shell.close();
            }
            "PreferencesCancel" => self.shell.close(),
            "PickColor" => self.pick_color(get_str(message, "key")?, id("value").unwrap_or(0)),
            "PickFilePath" => self.pick_file_path(get_str(message, "key")?),
            _ => return None,
        }
        Some(())
    }

    /// メッセージを送ってきたWebUIに返信する。
    fn send(&self, command: &str) {
        self.shell.post(self.shell.view(), command, Value::Null);
    }

    fn text(&self, id: StringId) -> String {
        self.state.read(|state| state.strings.get(id).to_owned())
    }

    fn show_popup(&self) -> bool {
        self.state.read(|state| state.config.preferences.show_popup)
    }

    fn error(&self, id: StringId) {
        self.shell.message_box(&self.text(id), MessageKind::Error);
    }

    /// 取り消せない操作の確認。確認を表示しない設定なら、常に`true`を返す。
    fn confirm(&self, id: StringId) -> bool {
        !self.show_popup() || self.shell.message_box(&self.text(id), MessageKind::Warning)
    }

    /// メニューを表示し、選択された項目の処理を実行する。
    fn show_menu(&self, items: Vec<Item<'_>>) {
        fn build<'a>(items: Vec<Item<'a>>, actions: &mut Vec<Action<'a>>) -> Vec<MenuEntry> {
            items
                .into_iter()
                .map(|item| {
                    actions.push(item.action);
                    let id = actions.len();
                    MenuEntry {
                        label: item.label,
                        kind: item.kind,
                        enabled: item.enabled,
                        checked: item.checked,
                        children: build(item.children, actions),
                        id,
                    }
                })
                .collect()
        }
        let mut actions = Vec::new();
        let entries = build(items, &mut actions);
        let selected = self.shell.popup_menu(&entries);
        let action = selected
            .and_then(|id| id.checked_sub(1))
            .and_then(|index| actions.get_mut(index)?.take());
        if let Some(action) = action {
            action();
        }
    }

    /// 名前の入力ダイアログ。空の名前は受け付けない。
    fn input_name(
        &self,
        prompt: StringId,
        caption: StringId,
        text: &str,
        mut submit: impl FnMut(&str),
    ) {
        let input = InputBox {
            prompt: &self.text(prompt),
            caption: &self.text(caption),
            text,
        };
        self.shell.input_box(input, &mut |text| {
            if text.is_empty() {
                return Err(Rejected(Some(self.text(StringId::ErrorInvalidInput))));
            }
            submit(text);
            Ok(())
        });
    }

    /// 数値の入力の誤り。エラーを表示しない設定なら、ダイアログを開いたままにするだけにする。
    fn reject(&self, id: StringId) -> Result<(), Rejected> {
        Err(Rejected(self.show_popup().then(|| self.text(id))))
    }

    /// 座標の入力ダイアログ。
    fn input_position(&self, pos: Point, enable_x: bool, mut submit: impl FnMut(Point)) {
        let input = PositionBox {
            caption: &self.text(StringId::MenuEditorPosition),
            pos,
            enable_x,
        };
        self.shell.position_box(input, &mut submit);
    }

    fn copy(&self, code: i32) {
        if !self.shell.copy_text(&code.to_string()) && self.show_popup() {
            self.error(StringId::ErrorCodeCopyFailed);
        }
    }

    fn button_copy(&self) {
        self.copy(
            self.state
                .read(|state| state.editor.track_param(state.config.edit_mode)),
        );
    }

    fn button_curve_code(&self) {
        let input = InputBox {
            prompt: &self.text(StringId::PromptCurveCode),
            caption: &self.text(StringId::CaptionCurveCode),
            text: "",
        };
        self.shell.input_box(input, &mut |text| {
            let digits = text.strip_prefix('-').unwrap_or(text);
            if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                return self.reject(StringId::ErrorInvalidInput);
            }
            let Ok(code) = text.parse::<i32>() else {
                return self.reject(StringId::ErrorOutOfRange);
            };
            let decoded = self.state.write(|state| {
                state
                    .editor
                    .numeric_mut(state.config.edit_mode)
                    .is_some_and(|curve| curve.decode(code))
            });
            // 整数であっても、カーブとして解釈できないコードは何も変えずに閉じる
            if decoded {
                self.send("UpdateHandlePosition");
            }
            Ok(())
        });
    }

    fn button_save(&self) {
        let (prompt, caption) = (StringId::PromptPresetName, StringId::CaptionPresetCreate);
        self.input_name(prompt, caption, "", |name| {
            self.state.write(|state| {
                let curve = state.editor.curve(state.config.edit_mode).duplicate();
                state.presets.add(curve, name.to_owned());
            });
            self.send("UpdatePresets");
        });
    }

    fn button_clear(&self) {
        if !self.confirm(StringId::WarningResetCurve) {
            return;
        }
        self.state.write(|state| {
            let editor = &mut state.editor;
            match state.config.edit_mode {
                EditMode::Normal => editor.normal.current_mut().clear(),
                EditMode::Value => {}
                EditMode::Script => editor.script.current_mut().clear(),
                mode => {
                    if let Some(curve) = editor.numeric_mut(mode) {
                        curve.clear();
                    }
                }
            }
        });
        self.send("UpdateControl");
        self.send("UpdateEditor");
    }

    fn button_others(&self) {
        let (layout, has_update) = self
            .state
            .read(|state| (state.config.layout_mode, state.update.is_some()));
        let layout_item = |label, mode| {
            Item::new(self.text(label), move || {
                self.state.write(|state| state.config.layout_mode = mode);
                self.send("ChangeLayoutMode");
            })
            .radio()
            .checked(layout == mode)
        };
        let mut items = Vec::new();
        if has_update {
            items.push(Item::new(
                self.text(StringId::MenuOthersNotificationUpdateAvailable),
                || self.shell.update_dialog(),
            ));
            items.push(Item::separator());
        }
        items.extend([
            Item::submenu(
                self.text(StringId::MenuOthersPanelLayout),
                vec![
                    layout_item(
                        StringId::MenuOthersPanelLayoutVertical,
                        LayoutMode::Vertical,
                    ),
                    layout_item(
                        StringId::MenuOthersPanelLayoutHorizontal,
                        LayoutMode::Horizontal,
                    ),
                ],
            ),
            // 拡張機能は、元のプラグインでも未実装
            Item::submenu(
                self.text(StringId::MenuOthersExtension),
                vec![
                    Item::new(self.text(StringId::MenuOthersExtensionManage), || {}).enabled(false),
                ],
            ),
            Item::new(self.text(StringId::MenuOthersReloadUI), || {
                self.shell.reload();
            }),
            Item::separator(),
            Item::new(self.text(StringId::MenuOthersPreferences), || {
                self.shell.open_view(View::Preferences);
            }),
            Item::separator(),
            Item::new(self.text(StringId::MenuOthersHelp), || {
                self.shell.open_url(HELP_URL);
            }),
            Item::new(self.text(StringId::MenuOthersAbout), || {
                self.shell.about_dialog();
            }),
        ]);
        self.show_menu(items);
    }

    fn button_param(&self, id: CurveId) {
        let Some(params) = self
            .state
            .read(|state| Some(numeric_segment(state, id)?.params_string(4)))
        else {
            return;
        };
        let input = InputBox {
            prompt: &self.text(StringId::PromptCurveParam),
            caption: &self.text(StringId::CaptionCurveParam),
            text: &params,
        };
        self.shell.input_box(input, &mut |text| {
            let params: Option<Vec<f64>> = text.split(',').map(leading_number).collect();
            let applied = params.is_some_and(|params| {
                self.state.write(|state| {
                    edit_segment(state, id, |chain, index| chain[index].set_params(&params))
                        .unwrap_or(false)
                })
            });
            if !applied {
                return self.reject(StringId::ErrorInvalidInput);
            }
            self.send("UpdateHandlePosition");
            Ok(())
        });
    }

    fn context_menu_graph(&self, mode: EditMode, id: CurveId) {
        let (curve_exists, locked, has_clipboard) = self.state.read(|state| {
            let curve = state.find(id).filter(|curve| curve.graph().is_some());
            (
                curve.is_some(),
                curve.is_some_and(CurveRef::is_locked),
                state.editor.clipboard.is_some(),
            )
        });
        let is_normal = mode == EditMode::Normal;
        let toggle = |label, command: Option<&'static str>, field: fn(&mut State) -> &mut bool| {
            let checked = self.state.write(|state| *field(state));
            Item::new(self.text(label), move || {
                self.state.write(|state| {
                    let value = field(state);
                    *value = !*value;
                });
                if let Some(command) = command {
                    self.send(command);
                }
            })
            .checked(checked)
        };
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuEditorCurveReverse), || {
                let reversed = self
                    .state
                    .write(|state| state.find_mut(id).map(reverse).is_some());
                if reversed {
                    self.send("UpdateHandlePosition");
                }
            })
            .enabled(!locked),
            Item::new(self.text(StringId::MenuEditorCurveModifier), || {
                self.shell.modifier_dialog(id);
            })
            .enabled(matches!(mode, EditMode::Normal | EditMode::Value) && !locked),
            Item::new(self.text(StringId::MenuEditorCurveCopy), || {
                self.state.write(|state| {
                    if let Some(CurveRef::Normal(curve)) = state.find(id) {
                        state.editor.clipboard = Some(curve.duplicate());
                    }
                });
            })
            .enabled(is_normal),
            Item::new(self.text(StringId::MenuEditorCurvePaste), || {
                self.state.write(|state| paste(state, id));
                self.send("UpdateControl");
            })
            .enabled(is_normal && has_clipboard && curve_exists && !locked),
            Item::separator(),
            toggle(StringId::MenuEditorCurveAlignHandle, None, |state| {
                &mut state.config.align_handle
            }),
            toggle(
                StringId::MenuEditorCurveShowScaleX,
                Some("UpdateAxisLabelVisibility"),
                |state| &mut state.config.show_x_label,
            ),
            toggle(
                StringId::MenuEditorCurveShowScaleY,
                Some("UpdateAxisLabelVisibility"),
                |state| &mut state.config.show_y_label,
            ),
            toggle(
                StringId::MenuEditorCurveShowHandle,
                Some("UpdateHandleVisibility"),
                |state| &mut state.config.show_handle,
            ),
            toggle(
                StringId::MenuEditorCurveShowVelocityGraph,
                Some("UpdateVelocityGraphVisibility"),
                |state| &mut state.config.show_velocity_graph,
            ),
        ]);
    }

    fn context_menu_segment(&self, curve_id: CurveId, segment_id: CurveId) {
        let Some((segment_type, locked, start)) = self.state.read(|state| {
            let Some(CurveRef::Normal(curve)) = state.find(curve_id) else {
                return None;
            };
            let segment = &curve.segments()[curve.position(segment_id)?];
            let base = &segment.base;
            Some((segment.segment_type(), base.locked, base.start))
        }) else {
            return;
        };
        let type_item = |label, new_type| {
            Item::new(self.text(label), move || {
                self.edit_normal(curve_id, |curve| {
                    curve.replace_segment(segment_id, new_type);
                });
                self.send("UpdateControl");
            })
            .radio()
            .checked(segment_type == new_type)
        };
        self.show_menu(vec![
            Item::submenu(
                self.text(StringId::MenuEditorSegmentType),
                vec![
                    type_item(StringId::CurveTypeLinear, SegmentType::Linear),
                    type_item(StringId::CurveTypeBezier, SegmentType::Bezier),
                    type_item(StringId::CurveTypeElastic, SegmentType::Elastic),
                    type_item(StringId::CurveTypeBounce, SegmentType::Bounce),
                ],
            ),
            Item::new(self.text(StringId::MenuEditorSegmentReverse), || {
                self.edit_normal(curve_id, |curve| curve.reverse_segment(segment_id));
                self.send("UpdateHandlePosition");
            }),
            Item::new(self.text(StringId::MenuEditorSegmentModifier), || {
                self.shell.modifier_dialog(segment_id);
            }),
            Item::new(self.text(StringId::MenuEditorPosition), || {
                self.input_position(start, true, |pos| {
                    self.state.write(|state| {
                        edit_segment(state, segment_id, |chain, index| {
                            begin_move_anchor(chain, index, HandleSide::Left);
                            move_anchor(chain, index, HandleSide::Left, pos);
                            end_move_anchor(chain, index, HandleSide::Left);
                        });
                    });
                    self.send("UpdateControl");
                });
            })
            .enabled(!locked),
        ]);
    }

    fn edit_normal(&self, id: CurveId, edit: impl FnOnce(&mut NormalCurve)) {
        self.state.write(|state| {
            if let Some(CurveMut::Normal(curve)) = state.find_mut(id) {
                edit(curve);
            }
        });
    }

    fn context_menu_bezier_handle(
        &self,
        id: CurveId,
        parent_id: CurveId,
        side: HandleSide,
        scale: Point,
    ) {
        let Some((handle, anchor, locked, has_neighbor)) = self.state.read(|state| {
            let CurveRef::Segment(chain, index) = state.find(id)? else {
                return None;
            };
            let segment = &chain[index];
            let anchor = match side {
                HandleSide::Left => segment.base.start,
                HandleSide::Right => segment.base.end,
            };
            Some((
                segment.handle(side)?,
                anchor,
                segment.base.locked,
                neighbor(chain, index, side).is_some(),
            ))
        }) else {
            return;
        };
        let move_to = |pos| {
            self.state.write(|state| {
                let ctx = menu_context(state);
                edit_segment(state, id, |chain, index| {
                    move_handle(chain, index, side, pos, false, ctx);
                });
            });
            self.send("UpdateHandlePosition");
        };
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuEditorHandleBezierRoot), || {
                move_to(anchor);
            }),
            Item::new(
                self.text(StringId::MenuEditorHandleBezierMatchAngle),
                || {
                    let ctx = self.state.read(menu_context);
                    self.edit_normal(parent_id, |curve| {
                        if let Some(index) = curve.position(id) {
                            curve.match_handle_angle(index, side, scale, ctx);
                        }
                    });
                    self.send("UpdateHandlePosition");
                },
            )
            .enabled(has_neighbor),
            Item::new(self.text(StringId::MenuEditorPosition), || {
                self.input_position(handle, true, move_to);
            })
            .enabled(!locked),
        ]);
    }

    fn context_menu_elastic_handle(&self, id: CurveId, handle: ElasticHandle) {
        self.context_menu_handle(
            id,
            handle == ElasticHandle::FreqDecay,
            |segment| elastic_handle(segment, handle),
            |segment, pos| set_elastic_handle(segment, handle, pos),
        );
    }

    fn context_menu_bounce_handle(&self, id: CurveId) {
        self.context_menu_handle(id, true, bounce_handle, set_bounce_handle);
    }

    /// 座標を入力するだけのハンドルのメニュー。
    fn context_menu_handle(
        &self,
        id: CurveId,
        enable_x: bool,
        get: impl Fn(&Segment) -> Option<Point>,
        set: impl Fn(&mut Segment, Point),
    ) {
        let Some((pos, locked)) = self.state.read(|state| {
            let segment = numeric_segment(state, id)?;
            Some((get(segment)?, segment.base.locked))
        }) else {
            return;
        };
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuEditorPosition), || {
                self.input_position(pos, enable_x, |pos| {
                    self.state.write(|state| {
                        edit_segment(state, id, |chain, index| set(&mut chain[index], pos));
                    });
                    self.send("UpdateHandlePosition");
                });
            })
            .enabled(!locked),
        ]);
    }

    fn context_menu_preset(&self) {
        let simple = self.state.read(|state| state.config.preset_simple_view);
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuPresetSimpleView), || {
                self.state
                    .write(|state| state.config.preset_simple_view = !simple);
                self.send("UpdatePresetLayout");
            })
            .checked(simple),
        ]);
    }

    fn context_menu_preset_item(&self, id: CurveId) {
        let Some((name, editable)) = self.state.read(|state| {
            let preset = state.presets.get(id)?;
            Some((preset.name.clone(), preset.collection != COLLECTION_DEFAULT))
        }) else {
            return;
        };
        self.show_menu(vec![
            Item::new(self.text(StringId::WordApply), || {
                self.show_apply_popup(Some(id));
            }),
            Item::separator(),
            Item::new(self.text(StringId::MenuPresetItemRename), || {
                let (prompt, caption) = (StringId::PromptPresetName, StringId::CaptionPresetRename);
                self.input_name(prompt, caption, &name, |name| {
                    self.state
                        .write(|state| state.presets.rename(id, name.to_owned()));
                    self.send("UpdatePresets");
                });
            })
            .enabled(editable),
            Item::new(self.text(StringId::MenuPresetItemRemove), || {
                if self.confirm(StringId::WarningRemovePreset) {
                    self.state.write(|state| state.presets.remove(id));
                    self.send("UpdatePresets");
                }
            })
            .enabled(editable),
        ]);
    }

    fn context_menu_idx(&self) {
        let (is_first, is_last) = self.state.read(|state| {
            let mode = state.config.edit_mode;
            (state.editor.index(mode) == 0, state.editor.is_last(mode))
        });
        let edit = |edit: fn(&mut State, EditMode)| {
            self.state
                .write(|state| edit(state, state.config.edit_mode));
            self.send("UpdateEditor");
        };
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuIDJumpToFirst), || {
                edit(|state, mode| {
                    state.editor.set_index(mode, 0);
                });
            })
            .enabled(!is_first),
            Item::new(self.text(StringId::MenuIDJumpToLast), || {
                edit(|state, mode| state.editor.jump_to_last(mode));
            })
            .enabled(!is_last),
            Item::separator(),
            Item::new(self.text(StringId::MenuIDDelete), || {
                if self.confirm(StringId::WarningDeleteId) {
                    edit(|state, mode| state.editor.pop(mode));
                }
            })
            .enabled(is_last && !is_first),
            // 元のプラグインでも、選択できるが何も起こらない
            Item::new(self.text(StringId::MenuIDDeleteAll), || {}),
        ]);
    }

    fn button_collection_add(&self) {
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuCollectionAddNew), || {
                let prompt = StringId::PromptCollectionName;
                let caption = StringId::CaptionCollectionCreate;
                self.input_name(prompt, caption, "", |name| {
                    self.state.write(|state| {
                        let id = state.presets.create_collection(name.to_owned());
                        state.presets.set_current_collection(id);
                    });
                    self.send("UpdatePresets");
                });
            }),
            Item::submenu(
                self.text(StringId::MenuCollectionAddImport),
                vec![
                    Item::new(self.text(StringId::MenuCollectionAddImportCecl), || {
                        self.import_collection();
                    }),
                    // Flowの形式の読み込みは、元のプラグインでも未実装
                    Item::new(self.text(StringId::MenuCollectionAddImportFlow), || {})
                        .enabled(false),
                ],
            ),
        ]);
    }

    fn import_collection(&self) {
        let filter = FileFilter {
            title: &self.text(StringId::CaptionCollectionImport),
            name: &self.text(StringId::WordCollectionFile),
            pattern: &format!("*.{COLLECTION_EXTENSION}"),
        };
        let Some(path) = self.shell.choose_collection_to_import(filter) else {
            return;
        };
        let data = read_collection(&path);
        let imported = data.is_some_and(|data| {
            self.state
                .write(|state| state.presets.import_collection(&data, &state.strings))
        });
        if !imported && self.show_popup() {
            self.error(StringId::ErrorCollectionImportFailed);
        }
        self.send("UpdatePresets");
    }

    fn button_collection(&self) {
        let (id, name) = self.state.read(|state| {
            let id = state.presets.current_collection();
            (id, state.presets.collection_name(id).to_owned())
        });
        let is_custom = Presets::is_custom(id);
        self.show_menu(vec![
            Item::new(self.text(StringId::MenuCollectionRename), || {
                let prompt = StringId::PromptCollectionName;
                let caption = StringId::CaptionCollectionRename;
                self.input_name(prompt, caption, &name, |name| {
                    self.state
                        .write(|state| state.presets.rename_collection(id, name.to_owned()));
                    self.send("UpdatePresets");
                });
            })
            .enabled(is_custom),
            Item::new(self.text(StringId::MenuCollectionRemove), || {
                if self.confirm(StringId::WarningRemoveCollection) {
                    self.state
                        .write(|state| state.presets.remove_collection(id));
                    self.send("UpdatePresets");
                }
            })
            .enabled(is_custom),
            Item::new(self.text(StringId::MenuCollectionExport), || {
                self.export_collection(id);
            }),
        ]);
    }

    fn export_collection(&self, id: u32) {
        let filter = FileFilter {
            title: &self.text(StringId::CaptionCollectionExport),
            name: &self.text(StringId::WordCollectionFile),
            pattern: &format!("*.{COLLECTION_EXTENSION}"),
        };
        let Some(target) = self.shell.choose_export_target(
            filter,
            &self.text(StringId::LabelCollectionOmitDate),
            &self.text(StringId::LabelCollectionSetIndent),
        ) else {
            return;
        };
        let stem = target
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let data = self
            .state
            .read(|state| state.presets.export_collection(id, &stem, target.omit_date));
        let text = if target.indent {
            serde_json::to_string_pretty(&data)
        } else {
            serde_json::to_string(&data)
        };
        let result = text
            .map_err(std::io::Error::from)
            .and_then(|text| write_file(&target.path, &text));
        if let Err(error) = result {
            // 元のプラグインは書き出しの失敗を知らせない。専用の文言もないため、OSのエラーを表示する
            log::error!("failed to export the collection: {error}");
            self.shell
                .message_box(&error.to_string(), MessageKind::Error);
        }
    }

    /// カーブを適用するトラックバーを選ぶポップアップを、WebUIに表示する。
    ///
    /// `preset`は適用するプリセット。`None`なら編集中のカーブを適用する。
    /// 選ばれたトラックバーは、`ApplyToTrack`で返ってくる。
    fn show_apply_popup(&self, preset: Option<CurveId>) {
        let selection = self.shell.selected_tracks();
        let effects: Vec<_> = selection
            .iter()
            .flat_map(|selection| {
                let effects = selection.effects_in_window_order();
                effects.map(|effect| popup_effect(effect, &selection.objects))
            })
            .collect();
        let name = self
            .state
            .read(|state| Some(state.presets.get(preset?)?.name.clone()));
        // メニューを閉じた直後は、キーボードの入力がWebUIに届かないことがある
        self.shell.focus();
        let options = json!({
            "curveId": preset,
            "name": name,
            "hasSelection": selection.is_some(),
            "effects": effects,
        });
        self.shell.post(View::Main, "ShowApplyPopup", options);
    }

    fn apply_to_track(&self, preset: Option<CurveId>, target: TrackTarget) {
        let ids = |state: &State| [state.editor.normal.len(), state.editor.script.len()];
        let Some((movement, ids_changed)) = self.state.write(|state| {
            let before = ids(state);
            let (mode, param) = match preset {
                None => {
                    let mode = state.config.edit_mode;
                    (mode, state.editor.track_param(mode))
                }
                Some(id) => {
                    let curve = state.presets.get(id)?.curve();
                    let mode = curve.as_ref().edit_mode()?;
                    (mode, state.editor.preset_track_param(curve)?)
                }
            };
            let movement = Movement::new(mode, state.config.apply_mode(mode), param);
            Some((movement, ids(state) != before))
        }) else {
            return;
        };
        if ids_changed {
            self.shell.post(View::Main, "UpdateIdxSize", Value::Null);
        }
        if !self.shell.set_movement(target, movement) && self.show_popup() {
            self.error(StringId::ErrorApplyFailed);
        }
    }

    fn on_curve_edit(&self, id: CurveId) {
        let (code, auto_copy, auto_apply) = self.state.read(|state| {
            let preferences = &state.config.preferences;
            (
                numeric_segment(state, id).and_then(Segment::encode),
                preferences.auto_copy,
                preferences.auto_apply,
            )
        });
        match code {
            Some(code) if auto_copy => self.copy(code),
            Some(_) => {}
            None if auto_apply => self.shell.redraw_preview(),
            None => {}
        }
    }

    fn apply_preset(&self, id: CurveId) {
        let Some((mode_changed, is_numeric)) = self.state.write(|state| {
            let curve = state.presets.get(id)?.curve().as_ref().duplicate();
            // 直線のプリセットは作れないため、必ずモードがある
            let mode = curve.as_ref().edit_mode()?;
            let mode_changed = state.config.edit_mode != mode;
            state.config.edit_mode = mode;
            let target = state.config.preferences.preset_apply_target;
            let overwrite = target == PresetApplyTarget::OverwriteCurrent && !mode_changed;
            let is_numeric = matches!(curve, Curve::Segment(_));
            place_preset(state, curve, overwrite);
            Some((mode_changed, is_numeric))
        }) else {
            return;
        };
        if mode_changed {
            self.send("ChangeEditMode");
        }
        self.send(match (is_numeric, mode_changed) {
            (false, _) => "UpdateEditor",
            // モードが変わらなければ、ハンドルを今の位置から動かして見せる
            (true, false) => "UpdateHandlePosition",
            (true, true) => "UpdateControl",
        });
    }

    fn apply_preferences(&self, message: &Value) {
        // 設定の値は、この時点で既に`setValuesJson`で変更されている
        self.shell.save_config();
        self.shell.update_color_scheme();
        self.shell.post(View::Main, "ApplyPreferences", Value::Null);
        if get_bool(message, "languageChanged").unwrap_or(false) {
            self.shell.message_box(
                &self.text(StringId::InfoRestartAviutl),
                MessageKind::Information,
            );
        }
    }

    fn pick_color(&self, key: &str, initial: u32) {
        if let Some(color) = self.shell.choose_color(initial) {
            let options = json!({ "key": key, "value": color });
            self.shell.post(self.shell.view(), "SetPrefValue", options);
        }
    }

    fn pick_file_path(&self, key: &str) {
        let filter = FileFilter {
            title: &self.text(StringId::CaptionSelectBackgroundImage),
            name: &self.text(StringId::WordImageFile),
            pattern: "*.bmp;*.jpg;*.jpeg;*.png;*.webp;*.jfif;*.gif",
        };
        if let Some(path) = self.shell.choose_image(filter) {
            let options = json!({ "key": key, "value": path });
            self.shell.post(self.shell.view(), "SetPrefValue", options);
        }
    }
}

/// ポップアップに表示する、エフェクト1つ分の項目。連動するトラックバーは1つにまとめる。
fn popup_effect(effect: &EffectTracks, objects: &[i64]) -> Value {
    let item = |tracks: Vec<&Track>| {
        let names = |name: fn(&Track) -> &str| tracks.iter().map(move |track| name(track));
        let target = TrackTarget {
            objects: objects.to_vec(),
            effect: effect.name.clone(),
            effect_index: effect.index,
            tracks: names(|track| &track.name).map(ToOwned::to_owned).collect(),
        };
        json!({
            "label": names(|track| &track.label).collect::<Vec<_>>().join("・"),
            "applied": tracks.iter().all(|track| track.applied),
            "enabled": !effect.locked && tracks.iter().all(|track| track.editable),
            "target": target.to_json(),
        })
    };
    json!({
        "label": match effect.index {
            0 => effect.label.clone(),
            index => format!("{} ({})", effect.label, index + 1),
        },
        "locked": effect.locked,
        "items": effect.groups().into_iter().map(item).collect::<Vec<_>>(),
    })
}

/// メニューから操作するときの状態。押されている修飾キーは操作に影響させない。
fn menu_context(state: &State) -> MoveContext {
    MoveContext {
        align_handle: state.config.align_handle,
        ..MoveContext::default()
    }
}

/// 整数値で表せるカーブ。「標準」カーブの中の、直線以外の区間も含む。
fn numeric_segment(state: &State, id: CurveId) -> Option<&Segment> {
    match state.find(id)? {
        CurveRef::Segment(chain, index) => {
            Some(&chain[index]).filter(|segment| segment.segment_type() != SegmentType::Linear)
        }
        _ => None,
    }
}

fn edit_segment<R>(
    state: &mut State,
    id: CurveId,
    edit: impl FnOnce(&mut [Segment], usize) -> R,
) -> Option<R> {
    match state.find_mut(id)? {
        CurveMut::Segment(chain, index) => Some(edit(chain, index)),
        _ => None,
    }
}

/// コピーした「標準」カーブで上書きする。
fn paste(state: &mut State, id: CurveId) {
    // 貼り付け先を探す間、コピーしたカーブを取り出しておく
    let Some(copied) = state.editor.clipboard.take() else {
        return;
    };
    if let Some(CurveMut::Normal(curve)) = state.find_mut(id) {
        curve.assign(&copied);
    }
    state.editor.clipboard = Some(copied);
}

/// プリセットのカーブをエディタに置く。`overwrite`なら、編集中のIDのカーブを上書きする。
fn place_preset(state: &mut State, curve: Curve, overwrite: bool) {
    let editor = &mut state.editor;
    // プリセットのカーブはロックされているので、編集できるようにする
    match curve {
        Curve::Normal(mut curve) => {
            curve.set_locked(false);
            let curves = &mut editor.normal;
            if overwrite && !curves.current().base.locked {
                curves.current_mut().assign(&curve);
            } else {
                curves.push(curve);
                curves.jump_to_last();
            }
        }
        Curve::Script(mut curve) => {
            curve.locked = false;
            let curves = &mut editor.script;
            if overwrite && !curves.current().locked {
                curves.current_mut().assign(&curve);
            } else {
                curves.push(curve);
                curves.jump_to_last();
            }
        }
        Curve::Value(mut curve) => {
            curve.base.locked = false;
            let curves = &mut editor.value;
            if overwrite && !curves.current().base.locked {
                curves.current_mut().base.assign(&curve.base);
            } else {
                curves.push(curve);
                curves.jump_to_last();
            }
        }
        Curve::Segment(curve) => {
            let mode = curve.edit_mode();
            if let Some((target, code)) = mode
                .and_then(|mode| editor.numeric_mut(mode))
                .zip(curve.encode())
            {
                target.decode(code);
            }
        }
    }
}

fn read_collection(path: &Path) -> Option<Value> {
    let text = std::fs::read(path)
        .inspect_err(|error| log::error!("failed to read {}: {error}", path.display()))
        .ok()?;
    serde_json::from_slice(&text)
        .inspect_err(|error| log::error!("failed to parse {}: {error}", path.display()))
        .ok()
}

/// 先頭の数値を読み取る。元のプラグイン(`std::stod`)と同じく、数値の後の文字は無視する。
fn leading_number(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let is_part = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E');
    let end = text.find(|c| !is_part(c)).unwrap_or(text.len());
    (1..=end).rev().find_map(|end| text[..end].parse().ok())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;
    use crate::core::curve::script::ScriptCurve;
    use crate::core::types::{ApplyMode, Language};

    /// ダイアログの操作をあらかじめ決めておき、送られたメッセージを記録する。
    #[derive(Default)]
    struct FakeShell {
        /// 選択するメニューの項目名。サブメニューの項目も名前だけで指定する。
        menu: RefCell<VecDeque<String>>,
        /// 入力ダイアログで順に「OK」を押すテキスト。
        input: RefCell<VecDeque<String>>,
        position: RefCell<Option<Point>>,
        cancel: bool,
        export: RefCell<Option<ExportTarget>>,
        import: RefCell<Option<PathBuf>>,
        selection: Option<Selection>,
        /// 最後に表示した、トラックバーを選ぶポップアップ。
        popup: RefCell<Value>,
        log: RefCell<Vec<String>>,
    }

    impl FakeShell {
        fn choosing(label: StringId, state: &SharedState) -> Self {
            let shell = Self::default();
            let label = state.read(|state| state.strings.get(label).to_owned());
            shell.menu.borrow_mut().push_back(label);
            shell
        }

        fn typing(self, texts: &[&str]) -> Self {
            self.input
                .borrow_mut()
                .extend(texts.iter().map(|text| (*text).to_owned()));
            self
        }

        fn record(&self, text: impl Into<String>) {
            self.log.borrow_mut().push(text.into());
        }

        fn take_log(&self) -> Vec<String> {
            self.log.take()
        }
    }

    fn find<'a>(items: &'a [MenuEntry], label: &str) -> Option<&'a MenuEntry> {
        items.iter().find_map(|item| {
            if item.label == label {
                Some(item)
            } else {
                find(&item.children, label)
            }
        })
    }

    impl Shell for FakeShell {
        fn post(&self, view: View, command: &str, options: Value) {
            if command == "ShowApplyPopup" {
                self.popup.replace(options);
                return;
            }
            self.record(if options.is_null() {
                format!("{view:?}:{command}")
            } else {
                format!("{view:?}:{command}:{options}")
            });
        }
        fn view(&self) -> View {
            View::Main
        }
        fn popup_menu(&self, items: &[MenuEntry]) -> Option<usize> {
            let label = self.menu.borrow_mut().pop_front()?;
            let item = find(items, &label).unwrap_or_else(|| panic!("no item: {label}"));
            if item.enabled {
                Some(item.id)
            } else {
                self.record("disabled");
                None
            }
        }
        fn message_box(&self, _: &str, kind: MessageKind) -> bool {
            self.record(format!("{kind:?}"));
            !self.cancel
        }
        fn input_box(
            &self,
            input: InputBox<'_>,
            submit: &mut dyn FnMut(&str) -> Result<(), Rejected>,
        ) {
            self.record(format!("input:{}", input.text));
            loop {
                let Some(text) = self.input.borrow_mut().pop_front() else {
                    return;
                };
                match submit(&text) {
                    Ok(()) => return,
                    Err(Rejected(error)) => self.record(format!("rejected:{}", error.is_some())),
                }
            }
        }
        fn position_box(&self, _: PositionBox<'_>, submit: &mut dyn FnMut(Point)) {
            if let Some(pos) = self.position.take() {
                submit(pos);
            }
        }
        fn modifier_dialog(&self, _: CurveId) {
            self.record("modifier_dialog");
        }
        fn preset_list_dialog(&self) {
            self.record("preset_list_dialog");
        }
        fn about_dialog(&self) {
            self.record("about_dialog");
        }
        fn update_dialog(&self) {
            self.record("update_dialog");
        }
        fn copy_text(&self, text: &str) -> bool {
            self.record(format!("copy:{text}"));
            true
        }
        fn open_url(&self, url: &str) {
            self.record(url);
        }
        fn choose_collection_to_import(&self, _: FileFilter<'_>) -> Option<PathBuf> {
            self.import.take()
        }
        fn choose_export_target(
            &self,
            _: FileFilter<'_>,
            _: &str,
            _: &str,
        ) -> Option<ExportTarget> {
            self.export.take()
        }
        fn choose_image(&self, _: FileFilter<'_>) -> Option<String> {
            Some("a.png".into())
        }
        fn choose_color(&self, initial: u32) -> Option<u32> {
            Some(initial + 1)
        }
        fn open_view(&self, view: View) {
            self.record(format!("open:{view:?}"));
        }
        fn focus(&self) {}
        fn close(&self) {
            self.record("close");
        }
        fn reload(&self) {
            self.record("reload");
        }
        fn update_color_scheme(&self) {
            self.record("update_color_scheme");
        }
        fn selected_tracks(&self) -> Option<Selection> {
            self.selection.clone()
        }
        fn set_movement(&self, target: TrackTarget, movement: Movement) -> bool {
            let (name, param) = (movement.name, movement.param);
            let (effect, index) = (target.effect, target.effect_index);
            let tracks = target.tracks.join("/");
            self.record(format!("{effect}:{index}:{tracks}={name}|{param}"));
            !self.cancel
        }
        fn redraw_preview(&self) {
            self.record("redraw");
        }
        fn save_config(&self) {
            self.record("save_config");
        }
    }

    fn shared() -> SharedState {
        SharedState::new(State::new(Language::English))
    }

    fn current_id(state: &SharedState) -> CurveId {
        state.read(|state| state.editor.curve_id(state.config.edit_mode))
    }

    #[test]
    fn numbers_are_read_like_stod() {
        assert_eq!(leading_number(" 1.5"), Some(1.5));
        assert_eq!(leading_number("-2e-1x"), Some(-0.2));
        assert_eq!(leading_number("3-4"), Some(3.));
        assert_eq!(leading_number(".5"), Some(0.5));
        assert_eq!(leading_number(""), None);
        assert_eq!(leading_number("x1"), None);
    }

    #[test]
    fn curve_code_dialog() {
        let state = shared();
        let message = json!({ "command": "ButtonCurveCode" });
        state.write(|state| state.config.edit_mode = EditMode::Bezier);
        let shell = FakeShell::default().typing(&["abc", "-", "99999999999", "-342375882"]);
        handle_message(&state, &shell, &message);
        assert_eq!(
            shell.take_log(),
            [
                "input:",
                "rejected:true",
                "rejected:true",
                "rejected:true",
                "Main:UpdateHandlePosition"
            ]
        );
        assert_eq!(
            state.read(|state| state.editor.bezier.encode()),
            Some(-342375882)
        );

        state.write(|state| state.config.preferences.show_popup = false);
        let shell = FakeShell::default().typing(&["abc", "0"]);
        handle_message(&state, &shell, &message);
        assert!(shell.take_log().contains(&"rejected:false".to_owned()));
    }

    #[test]
    fn param_dialog() {
        let state = shared();
        state.write(|state| state.config.edit_mode = EditMode::Bounce);
        let message = json!({ "command": "ButtonParam", "curveId": current_id(&state) });
        let shell = FakeShell::default().typing(&["0.5", "0.5, x", "0.5, 0.25"]);
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log().len(), 4);
        let params = state.read(|state| state.editor.bounce.params_string(2));
        assert_eq!(params, "0.50, 0.25");
    }

    #[test]
    fn preset_round_trip() {
        let state = shared();
        let shell = FakeShell::default().typing(&["", "mine"]);
        handle_message(&state, &shell, &json!({ "command": "ButtonSave" }));
        assert_eq!(
            shell.take_log(),
            ["input:", "rejected:true", "Main:UpdatePresets"]
        );
        let preset = state.read(|state| state.presets.presets().last().unwrap().id());

        // 既定では、新しいIDに適用する
        let message = json!({ "command": "ApplyPreset", "curveId": preset });
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Main:UpdateEditor"]);
        state.read(|state| {
            assert_eq!(state.editor.normal.len(), 2);
            assert_eq!(state.editor.normal.index(), 1);
            assert!(!state.editor.normal.current().base.locked);
        });

        // 現在のIDに上書きする設定
        state.write(|state| {
            let preferences = &mut state.config.preferences;
            preferences.preset_apply_target = PresetApplyTarget::OverwriteCurrent;
        });
        let before = current_id(&state);
        handle_message(&state, &shell, &message);
        assert_eq!(current_id(&state), before);
        state.read(|state| assert_eq!(state.editor.normal.len(), 2));

        // モードが変わる場合は、上書きの設定でも新しいIDに適用する
        state.write(|state| state.config.edit_mode = EditMode::Script);
        shell.take_log();
        handle_message(&state, &shell, &message);
        assert_eq!(
            shell.take_log(),
            ["Main:ChangeEditMode", "Main:UpdateEditor"]
        );
        state.read(|state| assert_eq!(state.editor.normal.len(), 3));
    }

    fn selection() -> Selection {
        let track = |name: &str, group: Option<&str>| Track {
            name: name.to_owned(),
            label: format!("{name}*"),
            applied: false,
            editable: true,
            group: group.map(|name| (name.to_owned(), 3)),
        };
        let effect = |name: &str, index, tracks| EffectTracks {
            name: name.to_owned(),
            label: format!("{name}*"),
            index,
            is_output: name == "標準描画",
            locked: false,
            tracks,
        };
        let position = ["X", "Y", "Z"].map(|name| track(name, Some("座標")));
        Selection {
            objects: vec![7, 8],
            effects: vec![
                effect("標準描画", 0, position.to_vec()),
                effect("A&B", 0, vec![track("範囲", None)]),
                effect("A&B", 1, vec![track("強さ", None)]),
            ],
        }
    }

    fn selecting(selection: Option<Selection>) -> FakeShell {
        FakeShell {
            selection,
            ..FakeShell::default()
        }
    }

    /// `message`でポップアップを開き、`label`の項目を選ぶ。
    fn apply_to(state: &SharedState, shell: &FakeShell, message: &Value, label: &str) {
        handle_message(state, shell, message);
        let popup = shell.popup.take();
        let item = popup["effects"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|effect| effect["items"].as_array().unwrap())
            .find(|item| item["label"] == label)
            .unwrap_or_else(|| panic!("no item: {label}"));
        let message = json!({
            "command": "ApplyToTrack",
            "curveId": popup["curveId"],
            "target": item["target"],
        });
        handle_message(state, shell, &message);
    }

    #[test]
    fn current_curve_is_applied_to_the_chosen_track() {
        let state = shared();
        let button = json!({ "command": "ButtonApply" });
        let shell = selecting(Some(selection()));
        apply_to(&state, &shell, &button, "X*・Y*・Z*");
        assert_eq!(shell.take_log(), ["標準描画:0:X/Y/Z=Type1@Curve Editor|1"]);

        // モードごとに、移動方法と適用モードが決まる
        state.write(|state| {
            state.config.edit_mode = EditMode::Bounce;
            let mode = ApplyMode::IgnoreMidPoint;
            state.config.set_apply_mode(EditMode::Bounce, mode);
        });
        apply_to(&state, &shell, &button, "強さ*");
        let code = state.read(|state| state.editor.bounce.encode().unwrap());
        assert_eq!(
            shell.take_log(),
            [format!("A&B:1:強さ=Type2(中間点無視)@Curve Editor|{code}")]
        );
    }

    #[test]
    fn apply_popup_shows_the_state_of_the_tracks() {
        let state = shared();
        let mut selection = selection();
        selection.effects[0].tracks[0].applied = true;
        selection.effects[1].tracks[0].applied = true;
        selection.effects[1].tracks[0].editable = false;
        selection.effects[2].locked = true;
        let shell = selecting(Some(selection));
        handle_message(&state, &shell, &json!({ "command": "ButtonApply" }));
        let popup = shell.popup.take();
        assert_eq!(popup["curveId"], Value::Null);
        assert_eq!(popup["name"], Value::Null);
        assert_eq!(popup["hasSelection"], true);
        let effects: Vec<_> = popup["effects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|effect| {
                let item = &effect["items"][0];
                json!([
                    effect["label"],
                    effect["locked"],
                    item["enabled"],
                    item["applied"]
                ])
            })
            .collect();
        assert_eq!(
            effects,
            [
                // まとめたうちの一部だけに適用されている場合は、適用済みにしない
                json!(["標準描画*", false, true, false]),
                json!(["A&B*", false, false, true]),
                json!(["A&B* (2)", true, false, false]),
            ]
        );
        assert!(shell.take_log().is_empty());
    }

    #[test]
    fn nothing_is_applied_without_tracks() {
        let state = shared();
        let button = json!({ "command": "ButtonApply" });
        let shell = selecting(None);
        handle_message(&state, &shell, &button);
        let popup = shell.popup.take();
        assert_eq!(popup["hasSelection"], false);
        assert_eq!(popup["effects"], json!([]));

        let shell = selecting(Some(Selection {
            effects: Vec::new(),
            ..selection()
        }));
        handle_message(&state, &shell, &button);
        let popup = shell.popup.take();
        assert_eq!(popup["hasSelection"], true);
        assert_eq!(popup["effects"], json!([]));

        let shell = FakeShell {
            cancel: true,
            ..selecting(Some(selection()))
        };
        apply_to(&state, &shell, &button, "範囲*");
        assert_eq!(
            shell.take_log(),
            ["A&B:0:範囲=Type1@Curve Editor|1", "Error"]
        );
    }

    #[test]
    fn presets_are_applied_without_changing_the_editor() {
        let state = shared();
        let menu = |id: CurveId| json!({ "command": "ContextMenuPresetItem", "curveId": id });
        let (normal, script, bezier) = state.write(|state| {
            let mut curve = NormalCurve::default();
            curve.add_anchor(Point::new(0.5, 0.2), 1.);
            state.presets.add(Curve::Normal(curve), "a".into());
            let curve = ScriptCurve::new("return 1".into());
            state.presets.add(Curve::Script(curve), "b".into());
            let curve = state.editor.bezier.duplicate();
            state.presets.add(Curve::Segment(curve), "c".into());
            let ids: Vec<_> = state.presets.presets().iter().map(|p| p.id()).collect();
            let [.., normal, script, bezier] = ids[..] else {
                unreachable!()
            };
            (normal, script, bezier)
        });
        let shell = selecting(Some(selection()));
        let label = state.read(|state| state.strings.get(StringId::WordApply).to_owned());
        let apply = |id| {
            shell.menu.borrow_mut().push_back(label.clone());
            apply_to(&state, &shell, &menu(id), "範囲*");
        };
        let before = current_id(&state);

        // コードで表せないカーブは、IDの一覧に加える
        apply(normal);
        let applied = "A&B:0:範囲=Type1@Curve Editor|2";
        assert_eq!(shell.take_log(), ["Main:UpdateIdxSize", applied]);
        // もう一度適用しても、IDは増えない
        apply(normal);
        assert_eq!(shell.take_log(), [applied]);
        // ロックが解除されたカーブは変更されるかもしれないので、使わない
        state.write(|state| state.editor.normal.curves_mut()[1].set_locked(false));
        apply(normal);
        let applied = "A&B:0:範囲=Type1@Curve Editor|3";
        assert_eq!(shell.take_log(), ["Main:UpdateIdxSize", applied]);

        apply(script);
        let applied = "A&B:0:範囲=Type1(中間点無視)@Curve Editor|524290";
        assert_eq!(shell.take_log(), ["Main:UpdateIdxSize", applied]);

        apply(bezier);
        let code = state.read(|state| state.editor.bezier.encode().unwrap());
        assert_eq!(
            shell.take_log(),
            [format!("A&B:0:範囲=Type1@Curve Editor|{code}")]
        );

        assert_eq!(current_id(&state), before);
        state.read(|state| {
            assert_eq!(state.config.edit_mode, EditMode::Normal);
            assert_eq!(state.editor.normal.index(), 0);
            assert_eq!(state.editor.script.index(), 0);
        });
    }

    #[test]
    fn numeric_presets_move_the_handles() {
        let state = shared();
        let (preset, code) = state.read(|state| {
            let presets = state.presets.presets();
            let preset = presets.iter().find(|preset| preset.name == "easeInQuad");
            (preset.unwrap().id(), -342375882)
        });
        let shell = FakeShell::default();
        let message = json!({ "command": "ApplyPreset", "curveId": preset });
        handle_message(&state, &shell, &message);
        assert_eq!(
            shell.take_log(),
            ["Main:ChangeEditMode", "Main:UpdateControl"]
        );
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Main:UpdateHandlePosition"]);
        handle_message(&state, &shell, &json!({ "command": "ButtonCopy" }));
        assert_eq!(shell.take_log(), [format!("copy:{code}")]);
    }

    #[test]
    fn copy_and_paste() {
        let state = shared();
        let id = current_id(&state);
        state.write(|state| {
            let curve = state.editor.normal.current_mut();
            assert!(curve.add_anchor(Point::new(0.5, 0.2), 100.));
        });
        let message = json!({ "command": "ContextMenuGraph", "mode": 0, "curveId": id });
        let shell = FakeShell::choosing(StringId::MenuEditorCurvePaste, &state);
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["disabled"]);
        let shell = FakeShell::choosing(StringId::MenuEditorCurveCopy, &state);
        handle_message(&state, &shell, &message);

        state.write(|state| {
            state.editor.normal.set_index(1);
        });
        let id = current_id(&state);
        let message = json!({ "command": "ContextMenuGraph", "mode": 0, "curveId": id });
        let shell = FakeShell::choosing(StringId::MenuEditorCurvePaste, &state);
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Main:UpdateControl"]);
        state.read(|state| assert_eq!(state.editor.normal.current().segments().len(), 2));
        assert_eq!(current_id(&state), id);
    }

    #[test]
    fn segment_menu() {
        let state = shared();
        let id = current_id(&state);
        let segment = state.write(|state| {
            let curve = state.editor.normal.current_mut();
            curve.add_anchor(Point::new(0.5, 0.2), 100.);
            curve.segments()[1].id()
        });
        let message =
            json!({ "command": "ContextMenuSegment", "curveId": id, "segmentId": segment });
        let shell = FakeShell::choosing(StringId::MenuEditorPosition, &state);
        shell.position.replace(Some(Point::new(0.75, 0.5)));
        handle_message(&state, &shell, &message);
        state.read(|state| {
            let segments = state.editor.normal.current().segments();
            assert_eq!(segments[0].base.end, Point::new(0.75, 0.5));
            assert_eq!(segments[1].base.start, Point::new(0.75, 0.5));
        });
        let shell = FakeShell::choosing(StringId::CurveTypeElastic, &state);
        handle_message(&state, &shell, &message);
        state.read(|state| {
            let segments = state.editor.normal.current().segments();
            assert_eq!(segments[1].segment_type(), SegmentType::Elastic);
        });
    }

    #[test]
    fn idx_menu() {
        let state = shared();
        let message = json!({ "command": "ContextMenuIdx" });
        let shell = FakeShell::choosing(StringId::MenuIDDelete, &state);
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["disabled"]);
        state.write(|state| {
            state.editor.normal.set_index(1);
        });
        let mut shell = FakeShell::choosing(StringId::MenuIDDelete, &state);
        shell.cancel = true;
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Warning"]);
        let shell = FakeShell::choosing(StringId::MenuIDDelete, &state);
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Warning", "Main:UpdateEditor"]);
        state.read(|state| assert_eq!(state.editor.normal.len(), 1));
    }

    #[test]
    fn collections_are_exported_and_imported() {
        let state = shared();
        let path = std::env::temp_dir().join(format!("curve_editor_{}.cecl", std::process::id()));
        let shell = FakeShell::choosing(StringId::MenuCollectionExport, &state);
        shell.export.replace(Some(ExportTarget {
            path: path.clone(),
            omit_date: true,
            indent: true,
        }));
        handle_message(&state, &shell, &json!({ "command": "ButtonCollection" }));
        let shell = FakeShell::choosing(StringId::MenuCollectionAddImportCecl, &state);
        shell.import.replace(Some(path.clone()));
        let message = json!({ "command": "ButtonCollectionAdd" });
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Main:UpdatePresets"]);
        state.read(|state| {
            assert_eq!(state.presets.collections().len(), 4);
            assert_eq!(state.presets.presets().len(), 37 * 2);
        });

        std::fs::write(&path, "broken").unwrap();
        let shell = FakeShell::choosing(StringId::MenuCollectionAddImportCecl, &state);
        shell.import.replace(Some(path.clone()));
        handle_message(&state, &shell, &message);
        assert_eq!(shell.take_log(), ["Error", "Main:UpdatePresets"]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn curve_edits_are_applied_automatically() {
        let state = shared();
        let shell = FakeShell::default();
        let edit = |state: &SharedState| {
            let message = json!({ "command": "OnCurveEdit", "curveId": current_id(state) });
            handle_message(state, &shell, &message);
            shell.take_log()
        };
        assert_eq!(edit(&state), ["redraw"]);
        state.write(|state| state.config.edit_mode = EditMode::Elastic);
        assert!(edit(&state).is_empty());
        state.write(|state| state.config.preferences.auto_copy = true);
        assert_eq!(edit(&state), ["copy:2554290"]);
    }

    #[test]
    fn preferences_and_other_messages() {
        let state = shared();
        let shell = FakeShell::default();
        let message = json!({ "command": "PreferencesOk", "languageChanged": true });
        handle_message(&state, &shell, &message);
        assert_eq!(
            shell.take_log(),
            [
                "save_config",
                "update_color_scheme",
                "Main:ApplyPreferences",
                "Information",
                "close"
            ]
        );
        let message = json!({ "command": "PickColor", "key": "curve_color", "value": 1 });
        handle_message(&state, &shell, &message);
        assert_eq!(
            shell.take_log(),
            [r#"Main:SetPrefValue:{"key":"curve_color","value":2}"#]
        );
        handle_message(&state, &shell, &json!({ "command": "JumpToIdx", "idx": 1 }));
        assert_eq!(shell.take_log(), ["Main:UpdateEditor", "close"]);
        for message in [
            json!({}),
            json!({ "command": "Unknown" }),
            json!({ "command": "JumpToIdx" }),
        ] {
            handle_message(&state, &shell, &message);
            assert!(shell.take_log().is_empty());
        }
    }
}
