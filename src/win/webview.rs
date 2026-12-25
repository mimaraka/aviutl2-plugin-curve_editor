//! WebUIを表示するWebView2。

use std::path::Path;

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
    ICoreWebView2, ICoreWebView2_13, ICoreWebView2Controller, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions, ICoreWebView2Settings3,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler,
    WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::core::{BOOL, HSTRING, Interface, PWSTR, Result, w};

use super::{guard, host_object};
use crate::bridge::HostObject;
use crate::core::types::Theme;

/// ファイルをWebUIにドラッグしたときに、そのファイルへ移動しないようにする。
const PREVENT_FILE_DROP: windows::core::PCWSTR = w!(
    "window.addEventListener('dragover', (e) => { e.preventDefault(); }, false);\
     window.addEventListener('drop', (e) => { e.preventDefault(); }, false);"
);

#[derive(Clone)]
pub struct WebView {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
}

/// WebView2から届く通知。WebView2を作成したスレッドで呼ばれる。
pub struct Events {
    pub message_received: Box<dyn Fn(Value)>,
    /// ページの読み込みが終わった。引数は成功したかどうか。
    pub navigated: Box<dyn Fn(bool)>,
}

/// WebView2の作成を始める。作成が終わるか失敗したら`created`を呼び出す。
pub fn create(
    hwnd: HWND,
    data_dir: &Path,
    events: Events,
    created: impl FnOnce(Result<WebView>) + 'static,
) {
    // 途中の段階で失敗しても、必ず一度だけ結果を伝える
    let created = std::rc::Rc::new(std::cell::Cell::new(Some(created)));
    let finish = move |result| {
        if let Some(created) = created.take() {
            guard(|| created(result));
        }
    };
    let fail = finish.clone();
    let environment_created = move |result: Result<()>, environment| {
        let fail = finish.clone();
        let create_controller = || {
            result?;
            let environment: ICoreWebView2Environment =
                Option::ok_or(environment, windows::core::Error::from(E_POINTER))?;
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |result, controller| {
                    finish(result.and_then(|()| {
                        let controller = controller.ok_or(E_POINTER)?;
                        WebView::new(controller, events)
                    }));
                    Ok(())
                },
            ));
            unsafe { environment.CreateCoreWebView2Controller(hwnd, &handler) }
        };
        if let Err(error) = create_controller() {
            fail(Err(error));
        }
        Ok(())
    };
    if let Err(error) = create_environment(data_dir, Box::new(environment_created)) {
        fail(Err(error));
    }
}

type EnvironmentCreated =
    Box<dyn FnOnce(Result<()>, Option<ICoreWebView2Environment>) -> Result<()>>;

fn create_environment(data_dir: &Path, created: EnvironmentCreated) -> Result<()> {
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        // ローカルのHTMLからモジュールとフォントを読み込めるようにする
        options.set_additional_browser_arguments("--disable-web-security".to_owned());
        options.set_are_browser_extensions_enabled(false);
        options.set_exclusive_user_data_folder_access(false);
        options.set_enable_tracking_prevention(true);
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let user_data_dir = HSTRING::from(data_dir);
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(created);
    unsafe { loader::create_environment(data_dir, &user_data_dir, &options, &handler) }
}

/// WebView2の入口となる関数の呼び出し方。
#[cfg(target_env = "msvc")]
mod loader {
    use std::path::Path;

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        CreateCoreWebView2EnvironmentWithOptions,
        ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
        ICoreWebView2EnvironmentOptions,
    };
    use windows::core::{HSTRING, PCWSTR, Result};

    /// MSVC向けのビルドでは、プラグインに組み込まれているローダーを使う。
    pub unsafe fn create_environment(
        _: &Path,
        user_data_dir: &HSTRING,
        options: &ICoreWebView2EnvironmentOptions,
        handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    ) -> Result<()> {
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                user_data_dir,
                options,
                handler,
            )
        }
    }
}

#[cfg(not(target_env = "msvc"))]
mod loader {
    use std::ffi::c_void;
    use std::path::Path;

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler, ICoreWebView2EnvironmentOptions,
    };
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{Error, HRESULT, HSTRING, Interface, PCWSTR, Result, s};

    type CreateEnvironment = unsafe extern "system" fn(
        browser_dir: PCWSTR,
        user_data_dir: PCWSTR,
        options: *mut c_void,
        handler: *mut c_void,
    ) -> HRESULT;

    /// MSVC以外ではローダーを組み込めないので、プラグインと一緒に配布するDLLを使う。
    pub unsafe fn create_environment(
        data_dir: &Path,
        user_data_dir: &HSTRING,
        options: &ICoreWebView2EnvironmentOptions,
        handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    ) -> Result<()> {
        let path = HSTRING::from(data_dir.join("WebView2Loader.dll").as_path());
        unsafe {
            let library = LoadLibraryW(&path)?;
            let function = GetProcAddress(library, s!("CreateCoreWebView2EnvironmentWithOptions"))
                .ok_or_else(Error::from_thread)?;
            let function: CreateEnvironment = std::mem::transmute(function);
            function(
                PCWSTR::null(),
                PCWSTR(user_data_dir.as_ptr()),
                options.as_raw(),
                handler.as_raw(),
            )
            .ok()
        }
    }
}

impl WebView {
    fn new(controller: ICoreWebView2Controller, events: Events) -> Result<Self> {
        let Events {
            message_received,
            navigated,
        } = events;
        unsafe {
            let webview = controller.CoreWebView2()?;
            controller.SetIsVisible(true)?;

            let is_debug = cfg!(debug_assertions);
            let settings = webview.Settings()?;
            settings.SetAreHostObjectsAllowed(true)?;
            settings.SetIsScriptEnabled(true)?;
            settings.SetIsWebMessageEnabled(true)?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            settings.SetIsBuiltInErrorPageEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetAreDevToolsEnabled(is_debug)?;
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                settings.SetAreBrowserAcceleratorKeysEnabled(is_debug)?;
            }

            webview.AddScriptToExecuteOnDocumentCreated(PREVENT_FILE_DROP, None)?;
            for (name, object) in HostObject::ROOTS {
                let mut object = host_object::to_variant(object);
                webview.AddHostObjectToScript(&HSTRING::from(name), &mut object)?;
            }

            let mut token = 0;
            let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut json = PWSTR::null();
                args.WebMessageAsJson(&mut json)?;
                match serde_json::from_str(&take_pwstr(json)) {
                    Ok(message) => drop(guard(|| message_received(message))),
                    Err(error) => log::error!("received a broken message: {error}"),
                }
                Ok(())
            }));
            webview.add_WebMessageReceived(&handler, &mut token)?;
            let handler = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let mut success = BOOL(0);
                if let Some(args) = args {
                    args.IsSuccess(&mut success)?;
                }
                guard(|| navigated(success.as_bool()));
                Ok(())
            }));
            webview.add_NavigationCompleted(&handler, &mut token)?;

            Ok(Self {
                controller,
                webview,
            })
        }
    }

    pub fn navigate(&self, page: &Path) {
        report("open the page", unsafe {
            self.webview.Navigate(&HSTRING::from(page))
        });
    }

    pub fn reload(&self) {
        report("reload the page", unsafe { self.webview.Reload() });
    }

    pub fn post(&self, message: &Value) {
        let message = HSTRING::from(message.to_string());
        report("send a message", unsafe {
            self.webview.PostWebMessageAsJson(&message)
        });
    }

    pub fn set_bounds(&self, bounds: RECT) {
        report("resize", unsafe { self.controller.SetBounds(bounds) });
    }

    /// 親ウィンドウが動いたことを伝える。ドロップダウンなどの表示位置に使われる。
    pub fn parent_moved(&self) {
        report("move", unsafe {
            self.controller.NotifyParentWindowPositionChanged()
        });
    }

    pub fn focus(&self) {
        report("move the focus", unsafe {
            self.controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
        });
    }

    pub fn set_theme(&self, theme: Theme) {
        // 古いランタイムでは変更できず、システムの設定に従う
        let Ok(webview) = self.webview.cast::<ICoreWebView2_13>() else {
            return;
        };
        let scheme = match theme {
            Theme::System => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
            Theme::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
            Theme::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        };
        report("change the theme", unsafe {
            webview
                .Profile()
                .and_then(|profile| profile.SetPreferredColorScheme(scheme))
        });
    }

    pub fn close(&self) {
        report("close", unsafe { self.controller.Close() });
    }
}

fn report(operation: &str, result: Result<()>) {
    if let Err(error) = result {
        log::error!("WebView2: failed to {operation}: {error}");
    }
}
