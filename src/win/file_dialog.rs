//! ファイルと色の選択ダイアログ。

use std::cell::RefCell;
use std::path::PathBuf;

use windows::Win32::Foundation::{COLORREF, ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileDialog,
    IFileDialogCustomize, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Interface, PCWSTR, Result};

use super::top_level;
use crate::app::{COLLECTION_EXTENSION, ExportTarget, FileFilter};

const OMIT_DATE: u32 = 0;
const INDENT: u32 = 1;

pub fn open(owner: HWND, filter: FileFilter<'_>) -> Option<PathBuf> {
    let choose = || unsafe {
        let dialog: IFileDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FILEMUSTEXIST)?;
        set_filter(&dialog, filter)?;
        show(&dialog, owner)
    };
    cancelled_or(choose())
}

pub fn save_collection(
    owner: HWND,
    filter: FileFilter<'_>,
    omit_date_label: &str,
    indent_label: &str,
) -> Option<ExportTarget> {
    let choose = || unsafe {
        let dialog: IFileDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_OVERWRITEPROMPT)?;
        dialog.SetDefaultExtension(&HSTRING::from(COLLECTION_EXTENSION))?;
        set_filter(&dialog, filter)?;
        let options: IFileDialogCustomize = dialog.cast()?;
        options.AddCheckButton(OMIT_DATE, &HSTRING::from(omit_date_label), false)?;
        options.AddCheckButton(INDENT, &HSTRING::from(indent_label), true)?;
        let path = show(&dialog, owner)?;
        Ok(ExportTarget {
            path,
            omit_date: options.GetCheckButtonState(OMIT_DATE)?.as_bool(),
            indent: options.GetCheckButtonState(INDENT)?.as_bool(),
        })
    };
    cancelled_or(choose())
}

unsafe fn set_filter(dialog: &IFileDialog, filter: FileFilter<'_>) -> Result<()> {
    let (name, pattern) = (HSTRING::from(filter.name), HSTRING::from(filter.pattern));
    let filters = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(name.as_ptr()),
        pszSpec: PCWSTR(pattern.as_ptr()),
    }];
    unsafe {
        dialog.SetFileTypes(&filters)?;
        dialog.SetTitle(&HSTRING::from(filter.title))
    }
}

unsafe fn show(dialog: &IFileDialog, owner: HWND) -> Result<PathBuf> {
    unsafe {
        dialog.Show(Some(top_level(owner)))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = HSTRING::from_wide(name.as_wide()).to_os_string().into();
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}

/// キャンセルされた場合と、ダイアログを使えなかった場合は`None`にする。
fn cancelled_or<T>(result: Result<T>) -> Option<T> {
    result
        .inspect_err(|error| {
            if error.code() != ERROR_CANCELLED.to_hresult() {
                log::error!("failed to show a file dialog: {error}");
            }
        })
        .ok()
}

pub fn choose_color(owner: HWND, initial: u32) -> Option<u32> {
    thread_local! {
        /// 「作成した色」の欄。AviUtl2を終了するまで残る。
        static CUSTOM_COLORS: RefCell<[COLORREF; 16]> = RefCell::default();
    }
    // 表示している間も他の処理が動くので、借用したままにしない
    let mut custom_colors = CUSTOM_COLORS.with_borrow(Clone::clone);
    let mut options = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: top_level(owner),
        rgbResult: COLORREF(initial),
        lpCustColors: custom_colors.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    let chosen = unsafe { ChooseColorW(&mut options) }.as_bool();
    CUSTOM_COLORS.set(custom_colors);
    chosen.then_some(options.rgbResult.0)
}
