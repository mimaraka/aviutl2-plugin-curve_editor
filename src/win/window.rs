//! WebUIを表示するウィンドウ。
//!
//! AviUtl2に登録するメインウィンドウと、そこから開くウィンドウを同じ仕組みで扱う。
//! ウィンドウの操作はすべてAviUtl2のメインスレッドで行う。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::Value;
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, ClientToScreen, GetSysColorBrush};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EVENT_OBJECT_LOCATIONCHANGE, GetClientRect,
    IDC_ARROW, LoadCursorW, OBJID_WINDOW, PostMessageW, RegisterClassExW, SetForegroundWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE, WM_DESTROY, WM_MOVE,
    WM_SIZE, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_POPUP, WS_POPUPWINDOW, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

use super::shell::WindowShell;
use super::webview::{self, Events, WebView};
use super::{guard, host, instance, message_box};
use crate::app::{self, MessageKind, PLUGIN_NAME, View};
use crate::core::config::{Config, WindowSize};
use crate::core::strings::StringId;

const CLASS_NAME: PCWSTR = w!("CurveEditorWindow");
/// WebUIから届いたメッセージを処理する。
const WM_PROCESS_INBOX: u32 = WM_APP + 1;
/// [`run_on_ui`]で渡された処理を実行する。
const WM_RUN_TASKS: u32 = WM_APP + 2;

const MAIN_WINDOW_SIZE: [i32; 2] = [550, 460];
const DEFAULT_DPI: u32 = 96;

struct ViewWindow {
    view: View,
    hwnd: HWND,
    /// 作成が終わるまでは`None`。
    webview: RefCell<Option<WebView>>,
    /// WebUIから届いた、まだ処理していないメッセージ。
    inbox: RefCell<VecDeque<Value>>,
    /// メッセージを処理している間は`true`。
    ///
    /// ダイアログを開いている間も新しいメッセージは届くが、届いた順に1件ずつ処理する。
    busy: Cell<bool>,
}

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<ViewWindow>>> = const { RefCell::new(Vec::new()) };
    static MOVE_HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(HWINEVENTHOOK(std::ptr::null_mut())) };
}

type Task = Box<dyn FnOnce() + Send>;

/// メインウィンドウのハンドル。他のスレッドから処理を依頼するときの宛先になる。なければ0。
static MAIN_WINDOW: AtomicUsize = AtomicUsize::new(0);
static TASKS: Mutex<VecDeque<Task>> = Mutex::new(VecDeque::new());

fn find(condition: impl Fn(&ViewWindow) -> bool) -> Option<Rc<ViewWindow>> {
    WINDOWS.with_borrow(|windows| windows.iter().find(|window| condition(window)).cloned())
}

fn find_view(view: View) -> Option<Rc<ViewWindow>> {
    find(|window| window.view == view)
}

fn find_hwnd(hwnd: HWND) -> Option<Rc<ViewWindow>> {
    find(|window| window.hwnd == hwnd)
}

/// メインウィンドウを作成する。AviUtl2に登録すると、AviUtl2のウィンドウの一部になる。
pub fn create_main() -> Result<HWND> {
    register_class()?;
    let [width, height] = MAIN_WINDOW_SIZE;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            &HSTRING::from(PLUGIN_NAME),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            width,
            height,
            None,
            None,
            Some(instance()),
            None,
        )?
    };
    MAIN_WINDOW.store(hwnd.0 as usize, Ordering::Release);
    open(View::Main, hwnd);

    // AviUtl2のウィンドウが動いても子ウィンドウにはWM_MOVEが届かないので、別に監視する
    let hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(location_changed),
            GetCurrentProcessId(),
            GetCurrentThreadId(),
            WINEVENT_OUTOFCONTEXT,
        )
    };
    MOVE_HOOK.set(hook);
    Ok(hwnd)
}

/// すべてのウィンドウを閉じる。
pub fn destroy_all() {
    let hook = MOVE_HOOK.replace(HWINEVENTHOOK::default());
    if !hook.is_invalid() {
        unsafe {
            let _ = UnhookWinEvent(hook);
        }
    }
    // メインウィンドウを閉じると、そこから開いたウィンドウも閉じられる
    if let Some(main) = find_view(View::Main) {
        destroy(main.hwnd);
    }
}

fn register_class() -> Result<()> {
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: instance(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: unsafe { GetSysColorBrush(COLOR_BTNFACE) },
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        let error = unsafe { GetLastError() };
        if error != ERROR_CLASS_ALREADY_EXISTS {
            return Err(error.to_hresult().into());
        }
    }
    Ok(())
}

/// メインウィンドウから開くウィンドウの、大きさの設定。
fn popup_size(config: &mut Config, view: View) -> Option<&mut WindowSize> {
    match view {
        View::Main => None,
        View::SelectIdx => Some(&mut config.select_idx_window_size),
        View::Preferences => Some(&mut config.preferences_window_size),
    }
}

/// ウィンドウを開く。既に開いていれば前面に出す。
pub fn open_popup(view: View) {
    if let Some(window) = find_view(view) {
        unsafe {
            let _ = SetForegroundWindow(window.hwnd);
        }
        return;
    }
    let Some(main) = find_view(View::Main) else {
        return;
    };
    match create_popup(main.hwnd, view) {
        Ok(hwnd) => open(view, hwnd),
        Err(error) => log::error!("failed to create a window: {error}"),
    }
}

fn create_popup(owner: HWND, view: View) -> Result<HWND> {
    const STYLE: WINDOW_STYLE = WINDOW_STYLE(
        WS_POPUPWINDOW.0
            | WS_CAPTION.0
            | WS_SYSMENU.0
            | WS_THICKFRAME.0
            | WS_VISIBLE.0
            | WS_CLIPCHILDREN.0,
    );
    let caption = match view {
        View::Preferences => StringId::CaptionPreferences,
        _ => StringId::CaptionSelectCurve,
    };
    let (caption, size) = host().state.write(|state| {
        let size = popup_size(&mut state.config, view).copied();
        (HSTRING::from(state.strings.get(caption)), size)
    });
    let size = size.unwrap_or(WindowSize {
        width: 300,
        height: 450,
    });
    let dpi = dpi(owner);
    let scale = |value: u32| (value * dpi / DEFAULT_DPI) as i32;
    let mut frame = RECT {
        right: scale(size.width),
        bottom: scale(size.height),
        ..Default::default()
    };
    let mut origin = POINT::default();
    unsafe {
        AdjustWindowRectExForDpi(&mut frame, STYLE, false, WINDOW_EX_STYLE(0), dpi)?;
        let _ = ClientToScreen(owner, &mut origin);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            &caption,
            STYLE,
            origin.x,
            origin.y,
            frame.right - frame.left,
            frame.bottom - frame.top,
            Some(owner),
            None,
            Some(instance()),
            None,
        )
    }
}

fn dpi(hwnd: HWND) -> u32 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => DEFAULT_DPI,
        dpi => dpi,
    }
}

/// 作成したウィンドウを登録し、WebUIの読み込みを始める。
fn open(view: View, hwnd: HWND) {
    WINDOWS.with_borrow_mut(|windows| {
        windows.push(Rc::new(ViewWindow {
            view,
            hwnd,
            webview: RefCell::default(),
            inbox: RefCell::default(),
            busy: Cell::default(),
        }));
    });
    let events = Events {
        message_received: Box::new(move |message| {
            // WebView2の通知の中でダイアログを開くとWebView2の処理が止まるので、後で処理する
            if let Some(window) = find_hwnd(hwnd) {
                window.inbox.borrow_mut().push_back(message);
                post_window_message(hwnd, WM_PROCESS_INBOX);
            }
        }),
        navigated: Box::new(move |success| {
            let Some(webview) = find_hwnd(hwnd).and_then(|window| window.webview()) else {
                return;
            };
            if success {
                let messages = host()
                    .state
                    .read(|state| app::initial_messages(state, view));
                for message in messages {
                    webview.post(&message);
                }
            } else {
                show_error(StringId::ErrorUILoadFailed);
            }
        }),
    };
    webview::create(hwnd, &host().data_dir, events, move |result| {
        let webview = match result {
            Ok(webview) => webview,
            Err(error) => {
                log::error!("failed to create a WebView2: {error}");
                show_error(StringId::ErrorUILoadFailed);
                return;
            }
        };
        let Some(window) = find_hwnd(hwnd) else {
            // 作成している間にウィンドウが閉じられた
            webview.close();
            return;
        };
        let theme = host().state.read(|state| state.config.preferences.theme);
        webview.set_theme(theme);
        window.webview.replace(Some(webview.clone()));
        window.fit_webview();
        webview.navigate(&host().data_dir.join("ui").join("index.html"));
    });
}

fn destroy(hwnd: HWND) {
    if let Err(error) = unsafe { DestroyWindow(hwnd) } {
        log::error!("failed to close a window: {error}");
    }
}

/// 開いたウィンドウを閉じる。メインウィンドウは閉じない。
pub fn close(hwnd: HWND) {
    if find_hwnd(hwnd).is_some_and(|window| window.view != View::Main) {
        destroy(hwnd);
    }
}

pub fn reload(hwnd: HWND) {
    if let Some(webview) = find_hwnd(hwnd).and_then(|window| window.webview()) {
        webview.reload();
    }
}

/// ウィンドウのWebUIにフォーカスを移す。
pub fn focus(hwnd: HWND) {
    if let Some(webview) = find_hwnd(hwnd).and_then(|window| window.webview()) {
        webview.focus();
    }
}

/// WebUIにメッセージを送る。`view`のウィンドウが開いていなければ何もしない。
pub fn post(view: View, command: &str, options: Value) {
    if let Some(webview) = find_view(view).and_then(|window| window.webview()) {
        webview.post(&app::message(command, options));
    }
}

/// テーマの設定をすべてのWebUIに反映する。
pub fn update_theme() {
    let theme = host().state.read(|state| state.config.preferences.theme);
    let webviews: Vec<_> = WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .filter_map(|window| window.webview())
            .collect()
    });
    for webview in webviews {
        webview.set_theme(theme);
    }
}

/// メインスレッドで実行する。どのスレッドからでも呼び出せる。
pub fn run_on_ui(task: impl FnOnce() + Send + 'static) {
    let hwnd = HWND(MAIN_WINDOW.load(Ordering::Acquire) as *mut _);
    if hwnd.is_invalid() {
        return;
    }
    TASKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push_back(Box::new(task));
    post_window_message(hwnd, WM_RUN_TASKS);
}

/// 今の処理が終わってから、メインウィンドウにエラーを表示する。
pub fn show_error(text: StringId) {
    run_on_ui(move || {
        if let Some(main) = find_view(View::Main) {
            let text = host()
                .state
                .read(|state| state.strings.get(text).to_owned());
            message_box(main.hwnd, &text, MessageKind::Error);
        }
    });
}

fn post_window_message(hwnd: HWND, message: u32) {
    if let Err(error) = unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) } {
        log::error!("failed to post a message: {error}");
    }
}

fn run_tasks() {
    loop {
        // 実行中に新しい処理が追加されることがあるので、ロックしたまま実行しない
        let task = TASKS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        match task {
            Some(task) => drop(guard(task)),
            None => break,
        }
    }
}

impl ViewWindow {
    fn webview(&self) -> Option<WebView> {
        self.webview.borrow().clone()
    }

    fn client_rect(&self) -> RECT {
        let mut rect = RECT::default();
        if let Err(error) = unsafe { GetClientRect(self.hwnd, &mut rect) } {
            log::error!("failed to get the size of a window: {error}");
        }
        rect
    }

    fn fit_webview(&self) {
        if let Some(webview) = self.webview() {
            webview.set_bounds(self.client_rect());
        }
    }

    fn process_inbox(&self) {
        if self.busy.replace(true) {
            return;
        }
        let shell = WindowShell::new(self.view, self.hwnd);
        loop {
            let message = self.inbox.borrow_mut().pop_front();
            let Some(message) = message else {
                break;
            };
            guard(|| app::handle_message(&host().state, &shell, &message));
        }
        self.busy.set(false);
    }

    fn save_size(&self) {
        let rect = self.client_rect();
        let dpi = dpi(self.hwnd);
        let unscale = |value: i32| (value.unsigned_abs() * DEFAULT_DPI + dpi / 2) / dpi;
        host().state.write(|state| {
            if let Some(size) = popup_size(&mut state.config, self.view) {
                *size = WindowSize {
                    width: unscale(rect.right),
                    height: unscale(rect.bottom),
                };
            }
        });
    }

    /// ウィンドウが破棄されるときの処理。
    fn destroyed(&self) {
        self.save_size();
        self.inbox.borrow_mut().clear();
        if let Some(webview) = self.webview.take() {
            webview.close();
        }
        WINDOWS.with_borrow_mut(|windows| windows.retain(|window| window.hwnd != self.hwnd));
        if self.view == View::Main {
            MAIN_WINDOW.store(0, Ordering::Release);
            TASKS.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if guard(|| handle_window_message(hwnd, message)) == Some(true) {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// 処理したメッセージでは`true`を返す。
fn handle_window_message(hwnd: HWND, message: u32) -> bool {
    let Some(window) = find_hwnd(hwnd) else {
        return false;
    };
    match message {
        WM_SIZE => window.fit_webview(),
        WM_MOVE => {
            if let Some(webview) = window.webview() {
                webview.parent_moved();
            }
        }
        // メインウィンドウを開いているかどうかは、AviUtl2が管理している
        WM_CLOSE if window.view == View::Main => {}
        WM_DESTROY => window.destroyed(),
        WM_PROCESS_INBOX => window.process_inbox(),
        WM_RUN_TASKS => run_tasks(),
        _ => return false,
    }
    true
}

unsafe extern "system" fn location_changed(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    guard(|| {
        let Some(main) = find_view(View::Main) else {
            return;
        };
        if hwnd != main.hwnd
            && super::top_level(main.hwnd) == hwnd
            && let Some(webview) = main.webview()
        {
            webview.parent_moved();
        }
    });
}
