//! AviUtl2とのやり取り。

use std::num::NonZeroIsize;

use aviutl2::generic::{
    EditState, GenericPlugin, GenericPluginTable, GlobalEditHandle, HostAppHandle, ProjectFile,
    SubPlugin,
};
use aviutl2::module::{
    ParamType, ScriptModule, ScriptModuleCallHandle, ScriptModuleFunctions, ScriptModuleTable,
};
use aviutl2::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use aviutl2::{AnyResult, AviUtl2Info};
use serde_json::Value;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, ICC_LINK_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};

use super::{host, initialize_host, tracks, update, window};
use crate::app::{PLUGIN_NAME, View};
use crate::core::project;
use crate::core::script::CurveSource;
use crate::core::strings::StringId;
use crate::core::track::{Movement, Selection, TrackTarget};
use crate::core::types::EditMode;
use crate::core::version::Version;

/// トラックバー移動スクリプトが`obj.module()`で指定する名前。
const MODULE_NAME: &str = "curve_editor";
/// プロジェクトファイルにカーブを保存するときのキー。
const PROJECT_KEY: &str = "curve_editor";

static EDIT_HANDLE: GlobalEditHandle = GlobalEditHandle::new();

fn information() -> String {
    format!("{PLUGIN_NAME} v{} by mimaraka", Version::current())
}

#[aviutl2::plugin(GenericPlugin)]
struct CurveEditorPlugin {
    main_window: MainWindow,
    module: SubPlugin<CurveEditorModule>,
    /// COMの初期化に成功したかどうか。成功した場合だけ後始末が必要になる。
    com_initialized: bool,
}

aviutl2::register_generic_plugin!(CurveEditorPlugin);

impl GenericPlugin for CurveEditorPlugin {
    fn new(info: AviUtl2Info) -> AnyResult<Self> {
        initialize_logger();
        initialize_host()?;
        // WebView2とファイルの選択ダイアログに必要
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if com.is_err() {
            log::error!("failed to initialize COM: {}", com.message());
        }
        let main_window = MainWindow(window::create_main()?.0 as isize);
        initialize_controls();
        Ok(Self {
            main_window,
            module: SubPlugin::new_script_module(&info)?,
            com_initialized: com.is_ok(),
        })
    }

    fn plugin_info(&self) -> GenericPluginTable {
        GenericPluginTable {
            name: PLUGIN_NAME.to_owned(),
            information: information(),
        }
    }

    fn register(&mut self, registry: &mut HostAppHandle) {
        if let Err(error) = registry.register_window_client(PLUGIN_NAME, &self.main_window) {
            log::error!("failed to register the window: {error}");
        }
        registry.register_script_module(Some(MODULE_NAME), &self.module);
        EDIT_HANDLE.init(registry.create_edit_handle());
        if host()
            .state
            .read(|state| state.config.preferences.notify_update)
        {
            update::check();
        }
    }

    /// プロジェクトを開いたときのほか、新しく作成したときにも呼ばれる。
    fn on_project_load(&mut self, project: &mut ProjectFile) {
        let data = project
            .get_param_string(PROJECT_KEY)
            .is_ok_and(|header| !header.is_empty())
            .then(|| project.deserialize::<Value>(PROJECT_KEY));
        let loaded = host().state.write(|state| match &data {
            None => {
                state.editor.reset_indexed();
                true
            }
            Some(Ok(data)) if project::load_json(&mut state.editor, data, &state.strings) => true,
            Some(_) => {
                state.editor.reset_indexed();
                false
            }
        });
        if !loaded {
            if let Some(Err(error)) = data {
                log::error!("failed to load the curves in the project: {error}");
            }
            window::show_error(StringId::ErrorDataLoadFailed);
        }
        window::run_on_ui(|| window::post(View::Main, "UpdateEditor", Value::Null));
    }

    fn on_project_save(&mut self, project: &mut ProjectFile) {
        let data = host().state.read(|state| project::to_json(&state.editor));
        if let Err(error) = project.serialize(PROJECT_KEY, &data) {
            log::error!("failed to save the curves in the project: {error}");
        }
    }
}

impl Drop for CurveEditorPlugin {
    fn drop(&mut self) {
        // ウィンドウの大きさも設定に含まれるので、先に閉じる
        window::destroy_all();
        let host = host();
        host.state.read(|state| {
            if let Err(error) = state.save_config(&host.data_dir) {
                log::error!("failed to save the config: {error}");
            }
            if let Err(error) = state.save_presets(&host.data_dir) {
                log::error!("failed to save the presets: {error}");
            }
        });
        if self.com_initialized {
            unsafe { CoUninitialize() };
        }
    }
}

/// AviUtl2に登録するウィンドウ。
struct MainWindow(isize);

impl HasWindowHandle for MainWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let handle = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
        // プラグインが破棄されるまで、このウィンドウは閉じられない
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

fn initialize_logger() {
    let level = if cfg!(debug_assertions) {
        aviutl2::tracing::Level::DEBUG
    } else {
        aviutl2::tracing::Level::INFO
    };
    // 既に設定されている場合は失敗するが、そのまま使える
    let _ = aviutl2::tracing_subscriber::fmt()
        .with_max_level(level)
        .event_format(aviutl2::logger::AviUtl2Formatter)
        .with_writer(aviutl2::logger::AviUtl2LogWriter)
        .try_init();
}

/// ダイアログで使うスライダーとリンクを使えるようにする。
fn initialize_controls() {
    let classes = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES | ICC_LINK_CLASS,
    };
    if !unsafe { InitCommonControlsEx(&classes) }.as_bool() {
        log::error!("failed to initialize the common controls");
        window::show_error(StringId::ErrorCommCtrlInitFailed);
    }
}

/// カーブの変更をプレビューに反映する。
///
/// AviUtl2には再描画だけを行う公開された関数がないので、編集済みの状態にしたうえで、
/// 今と同じ位置にカーソルを移動して更新を促す。
pub fn redraw_preview() {
    // 再生中や出力中は、放っておいても次のフレームから反映される
    if !EDIT_HANDLE.is_ready() || !matches!(EDIT_HANDLE.get_edit_state(), Ok(EditState::Edit)) {
        return;
    }
    let result = EDIT_HANDLE.call_edit_section(|edit| {
        edit.set_edited_state()?;
        edit.set_cursor_layer_frame(edit.info.layer, edit.info.frame)
    });
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::warn!("failed to redraw the preview: {error}"),
        Err(error) => log::warn!("failed to redraw the preview: {error}"),
    }
}

/// 選択中のオブジェクトのトラックバーを調べる。オブジェクトが選択されていなければ`None`を返す。
pub fn selected_tracks() -> Option<Selection> {
    tracks::selected(&EDIT_HANDLE)
}

/// トラックバーの移動方法を変更し、変更できた数を返す。
pub fn set_movement(target: TrackTarget, movement: Movement) -> usize {
    tracks::set_movement(&EDIT_HANDLE, target, movement)
}

/// トラックバー移動スクリプトにカーブの値を渡すモジュール。
#[aviutl2::plugin(ScriptModule)]
struct CurveEditorModule;

impl ScriptModule for CurveEditorModule {
    fn new(_: AviUtl2Info) -> AnyResult<Self> {
        Ok(Self)
    }

    fn plugin_info(&self) -> ScriptModuleTable {
        ScriptModuleTable {
            information: information(),
            functions: Self::functions(),
        }
    }
}

#[aviutl2::module::functions]
impl CurveEditorModule {
    /// `getcurve(mode, param, progress, start, end)`または
    /// `getcurve({mode=, param=}, progress, start, end)`。値を求められなければ何も返さない。
    #[direct]
    fn getcurve(params: &mut ScriptModuleCallHandle) {
        if let Some(value) = curve_value(params) {
            params.push_result_float(value);
        }
    }

    fn getversionstr() -> String {
        Version::current().to_string()
    }
}

fn curve_value(params: &ScriptModuleCallHandle) -> Option<f64> {
    let (mode, param, rest) = match params.get_param_type(0)? {
        ParamType::Table => {
            let mode = params.get_param_table_str(0, "mode").ok()??;
            let param = params.get_param_table_int(0, "param").ok()?;
            (EditMode::from_name(&mode)?, param, 1)
        }
        ParamType::Number => {
            let mode = EditMode::from_script_number(params.get_param_int(0).ok()?)?;
            (mode, number(params, 1) as i32, 2)
        }
        ParamType::String => {
            let mode = params.get_param_str(0).ok()?;
            let mode = match mode.trim().parse() {
                Ok(number) => EditMode::from_script_number(number)?,
                Err(_) => EditMode::from_name(&mode)?,
            };
            (mode, number(params, 1) as i32, 2)
        }
        _ => return None,
    };
    let [progress, start, end] = [rest, rest + 1, rest + 2].map(|index| number(params, index));
    host()
        .state
        .read(|state| state.editor.curve_value(mode, param, progress, start, end))
}

/// Luaの`lua_tonumber`と同じように、数値にできない引数は0として扱う。
fn number(params: &ScriptModuleCallHandle, index: usize) -> f64 {
    match params.get_param_type(index) {
        Some(ParamType::Number) => params.get_param_float(index).unwrap_or(0.),
        Some(ParamType::String) => params
            .get_param_str(index)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0.),
        _ => 0.,
    }
}
