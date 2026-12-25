//! コンテキストメニュー。

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, InsertMenuItemW, MENUITEMINFOW, MFS_CHECKED,
    MFS_DISABLED, MFS_ENABLED, MFT_RADIOCHECK, MFT_SEPARATOR, MFT_STRING, MIIM_FTYPE, MIIM_ID,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu,
};
use windows::core::{HSTRING, PWSTR, Result};

use crate::app::{MenuEntry, MenuKind};

/// カーソルの位置にメニューを表示し、選ばれた項目の番号を返す。
pub fn popup(owner: HWND, items: &[MenuEntry]) -> Option<usize> {
    let menu = match Menu::new(items) {
        Ok(menu) => menu,
        Err(error) => {
            log::error!("failed to create a menu: {error}");
            return None;
        }
    };
    let mut cursor = POINT::default();
    let flags = TPM_RETURNCMD | TPM_NONOTIFY;
    let selected = unsafe {
        let _ = GetCursorPos(&mut cursor);
        TrackPopupMenu(menu.0, flags, cursor.x, cursor.y, None, owner, None)
    };
    usize::try_from(selected.0).ok().filter(|&id| id != 0)
}

/// 使い終わったらサブメニューごと破棄されるメニュー。
struct Menu(HMENU);

impl Menu {
    fn new(items: &[MenuEntry]) -> Result<Self> {
        let menu = Self(unsafe { CreatePopupMenu()? });
        for (position, item) in (0..).zip(items) {
            let mut label = HSTRING::from(&item.label).to_vec();
            label.push(0);
            let submenu = match item.children.as_slice() {
                [] => None,
                children => Some(Menu::new(children)?),
            };
            let mut state = if item.enabled {
                MFS_ENABLED
            } else {
                MFS_DISABLED
            };
            if item.checked {
                state |= MFS_CHECKED;
            }
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID,
                fType: match item.kind {
                    MenuKind::String => MFT_STRING,
                    MenuKind::Radio => MFT_RADIOCHECK,
                    MenuKind::Separator => MFT_SEPARATOR,
                },
                fState: state,
                wID: item.id as u32,
                ..Default::default()
            };
            if item.kind != MenuKind::Separator {
                info.fMask |= MIIM_STRING;
                info.dwTypeData = PWSTR(label.as_mut_ptr());
            }
            if let Some(submenu) = &submenu {
                info.fMask |= MIIM_SUBMENU;
                info.hSubMenu = submenu.0;
            }
            unsafe { InsertMenuItemW(menu.0, position, true, &info)? };
            // 追加したサブメニューは、親のメニューと一緒に破棄される
            std::mem::forget(submenu);
        }
        Ok(menu)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        if let Err(error) = unsafe { DestroyMenu(self.0) } {
            log::warn!("failed to destroy a menu: {error}");
        }
    }
}
