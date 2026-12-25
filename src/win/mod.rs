//! Windowsに依存する部分。AviUtl2とのやり取り、ウィンドウ、WebView2、ダイアログを扱う。

mod dialog;
mod dialogs;
mod file_dialog;
mod host_object;
mod menu;
mod plugin;
mod shell;
mod tracks;
mod update;
mod webview;
mod window;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Foundation::{HINSTANCE, HMODULE, HWND};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, IDOK, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    MB_OKCANCEL, MessageBoxW, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::app::{MessageKind, PLUGIN_NAME};
use crate::core::types::Language;
use crate::state::{SharedState, State};

/// プラグイン全体で共有するデータ。
struct Host {
    state: SharedState,
    /// 設定とプリセットの保存先。WebUIのファイルもここに置く。
    data_dir: PathBuf,
    module: usize,
}

static HOST: OnceLock<Host> = OnceLock::new();

/// プラグインのDLLの場所を調べ、保存された設定を読み込む。
fn initialize_host() -> windows::core::Result<()> {
    let mut module = HMODULE::default();
    // ウィンドウやWebView2から呼び出される関数があるので、終了するまでDLLが解放されないようにする
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            PCWSTR(initialize_host as *const () as *const u16),
            &mut module,
        )?;
    }
    let data_dir = data_dir(&module_path(module)?);
    let state = State::load(&data_dir, system_language());
    HOST.get_or_init(|| Host {
        state: SharedState::new(state),
        data_dir,
        module: module.0 as usize,
    });
    Ok(())
}

fn host() -> &'static Host {
    HOST.get().expect("the plugin is initialized")
}

fn instance() -> HINSTANCE {
    HINSTANCE(host().module as *mut _)
}

fn module_path(module: HMODULE) -> windows::core::Result<PathBuf> {
    let mut buffer = vec![0; 260];
    loop {
        let length = unsafe { GetModuleFileNameW(Some(module), &mut buffer) } as usize;
        if length == 0 {
            return Err(windows::core::Error::from_thread());
        }
        if length < buffer.len() {
            return Ok(HSTRING::from_wide(&buffer[..length]).to_os_string().into());
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

/// 専用のサブフォルダに置かれていればそのフォルダ、`Plugin`の直下に置かれていれば`curve_editor`フォルダ。
fn data_dir(module: &Path) -> PathBuf {
    let dir = module.parent().unwrap_or(module);
    if dir.join("ui").join("index.html").exists() {
        dir.to_owned()
    } else {
        dir.join("curve_editor")
    }
}

/// Windowsの表示言語。対応していない言語では英語にする。
fn system_language() -> Language {
    const PRIMARY_LANGUAGE_MASK: u16 = 0x3FF;
    match unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE_MASK {
        0x11 => Language::Japanese,
        0x07 => Language::German,
        0x21 => Language::Indonesian,
        0x12 => Language::Korean,
        0x04 => Language::ChineseSimplified,
        _ => Language::English,
    }
}

/// Windowsから呼び出される関数の外にパニックを伝えると、AviUtl2ごと終了してしまうため、ここで止める。
fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(f))
        .inspect_err(|error| log::error!("panicked: {}", panic_message(error.as_ref())))
        .ok()
}

fn panic_message(error: &(dyn Any + Send)) -> &str {
    error
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| error.downcast_ref::<&str>().copied())
        .unwrap_or("unknown error")
}

/// ダイアログの親にするウィンドウ。プラグインのウィンドウはAviUtl2の子ウィンドウになりうる。
fn top_level(hwnd: HWND) -> HWND {
    unsafe { GetAncestor(hwnd, GA_ROOT) }
}

/// 「OK」が選ばれたら`true`を返す。
fn message_box(owner: HWND, text: &str, kind: MessageKind) -> bool {
    let style = match kind {
        MessageKind::Error => MB_ICONERROR | MB_OK,
        MessageKind::Information => MB_ICONINFORMATION | MB_OK,
        MessageKind::Warning => MB_ICONWARNING | MB_OKCANCEL,
    };
    let owner = top_level(owner);
    let (text, caption) = (HSTRING::from(text), HSTRING::from(PLUGIN_NAME));
    unsafe { MessageBoxW(Some(owner), &text, &caption, style) == IDOK }
}

fn open_url(url: &str) {
    let url = HSTRING::from(url);
    unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
}
