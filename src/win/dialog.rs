//! モーダルダイアログの表示と、コントロールの操作。

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DEFAULT_QUALITY, DeleteObject, HFONT,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED, NMHDR, TBM_SETPOS, TBM_SETRANGE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, DLGTEMPLATE, DialogBoxIndirectParamW, EndDialog, GWLP_USERDATA,
    GetDlgItem, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, SendMessageW,
    SetWindowLongPtrW, SetWindowTextW, WM_COMMAND, WM_HSCROLL, WM_INITDIALOG, WM_NOTIFY,
    WM_SETFONT, WM_USER,
};
use windows::core::{HSTRING, PCWSTR};

use super::{guard, instance, top_level};
use crate::template::Template;

/// スライダーの位置を取得するメッセージ。`windows`クレートには定義されていない。
const TBM_GETPOS: u32 = WM_USER;

/// ダイアログの動作。
///
/// コントロールを変更すると、その場で通知が届いて再び呼び出されることがあるので、`&self`で受け取る。
pub trait Handler {
    /// 表示する直前に呼ばれる。自分でフォーカスを移した場合は`false`を返す。
    fn init(&self, dialog: Dialog) -> bool;
    /// ボタンが押されたときや、コントロールの状態が変わったときに呼ばれる。
    fn command(&self, dialog: Dialog, id: u16, notification: u32);
    /// スライダーが動いたときに呼ばれる。
    fn scroll(&self, _dialog: Dialog, _slider: HWND) {}
    fn notify(&self, _header: &NMHDR) {}
}

/// 閉じるまで呼び出し元に戻らないダイアログを表示する。
pub fn show(owner: HWND, template: &Template<'_>, handler: &dyn Handler) {
    let data = template.build();
    let result = unsafe {
        DialogBoxIndirectParamW(
            Some(instance()),
            data.as_ptr().cast::<DLGTEMPLATE>(),
            Some(top_level(owner)),
            Some(dialog_proc),
            LPARAM(&raw const handler as isize),
        )
    };
    if result == -1 {
        let error = windows::core::Error::from_thread();
        log::error!("failed to show a dialog: {error}");
    }
}

unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    guard(|| {
        let dialog = Dialog(hwnd);
        if message == WM_INITDIALOG {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, lparam.0) };
        }
        let handler = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const &dyn Handler;
        // `show`が戻るまでは有効なポインタ。初期化の前にもメッセージは届く
        let Some(handler) = (unsafe { handler.as_ref() }) else {
            return false;
        };
        match message {
            WM_INITDIALOG => return handler.init(dialog),
            WM_COMMAND => {
                handler.command(dialog, wparam.0 as u16, (wparam.0 >> 16) as u32 & 0xFFFF)
            }
            WM_HSCROLL => handler.scroll(dialog, HWND(lparam.0 as *mut _)),
            WM_NOTIFY => handler.notify(unsafe { &*(lparam.0 as *const NMHDR) }),
            _ => return false,
        }
        true
    })
    .unwrap_or(false)
    .into()
}

#[derive(Debug, Clone, Copy)]
pub struct Dialog(HWND);

impl Dialog {
    pub fn hwnd(self) -> HWND {
        self.0
    }

    pub fn close(self) {
        if let Err(error) = unsafe { EndDialog(self.0, 0) } {
            log::error!("failed to close a dialog: {error}");
        }
    }

    /// コントロールのウィンドウ。テンプレートにないIDを渡した場合は、何も操作しないNULLになる。
    pub fn item(self, id: u16) -> HWND {
        unsafe { GetDlgItem(Some(self.0), id.into()) }.unwrap_or_default()
    }

    pub fn send(self, id: u16, message: u32, wparam: usize, lparam: isize) -> LRESULT {
        send(self.item(id), message, wparam, lparam)
    }

    /// 文字列を渡すメッセージを送る。
    pub fn send_text(self, id: u16, message: u32, text: &str) -> LRESULT {
        let text = HSTRING::from(text);
        self.send(id, message, 0, text.as_ptr() as isize)
    }

    pub fn text(self, id: u16) -> String {
        let item = self.item(id);
        let mut buffer = vec![0; unsafe { GetWindowTextLengthW(item) } as usize + 1];
        let length = unsafe { GetWindowTextW(item, &mut buffer) } as usize;
        String::from_utf16_lossy(&buffer[..length])
    }

    pub fn set_text(self, id: u16, text: &str) {
        if let Err(error) = unsafe { SetWindowTextW(self.item(id), &HSTRING::from(text)) } {
            log::error!("failed to set the text of a control: {error}");
        }
    }

    pub fn is_checked(self, id: u16) -> bool {
        self.send(id, BM_GETCHECK, 0, 0).0 == BST_CHECKED.0 as isize
    }

    pub fn set_checked(self, id: u16, checked: bool) {
        let state = if checked { BST_CHECKED } else { BST_UNCHECKED };
        self.send(id, BM_SETCHECK, state.0 as usize, 0);
    }

    pub fn enable(self, id: u16, enabled: bool) {
        unsafe {
            let _ = EnableWindow(self.item(id), enabled);
        }
    }

    pub fn focus(self, id: u16) {
        if let Err(error) = unsafe { SetFocus(Some(self.item(id))) } {
            log::warn!("failed to focus a control: {error}");
        }
    }

    /// スライダーの範囲と位置を設定する。
    pub fn set_slider(self, id: u16, [min, max]: [u16; 2], position: i32) {
        let range = u32::from(min) | u32::from(max) << 16;
        self.send(id, TBM_SETRANGE, 1, range as isize);
        self.send(id, TBM_SETPOS, 1, position as isize);
    }

    pub fn slider(self, id: u16) -> i32 {
        self.send(id, TBM_GETPOS, 0, 0).0 as i32
    }

    pub fn set_font(self, id: u16, font: &Font) {
        self.send(id, WM_SETFONT, font.0.0 as usize, 1);
    }

    /// 96dpiでのピクセル数を、ダイアログを表示しているディスプレイに合わせる。
    pub fn scale(self, pixels: i32) -> i32 {
        let dpi = unsafe { GetDpiForWindow(self.0) } as i32;
        if dpi == 0 { pixels } else { pixels * dpi / 96 }
    }
}

fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> LRESULT {
    unsafe { SendMessageW(hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }
}

/// 使い終わったら破棄されるフォント。
#[derive(Debug)]
pub struct Font(HFONT);

impl Font {
    pub fn new(name: PCWSTR, height: i32, weight: i32) -> Self {
        Self(unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                DEFAULT_QUALITY,
                0,
                name,
            )
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
