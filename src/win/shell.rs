//! WebUIからの操作に使う、Windowsの機能。

use std::path::PathBuf;

use serde_json::Value;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::{Error, Result};

use super::{dialogs, file_dialog, host, menu, message_box, open_url, plugin, window};
use crate::app::{
    ExportTarget, FileFilter, InputBox, MenuEntry, MessageKind, PositionBox, Rejected, Shell, View,
};
use crate::core::geom::Point;
use crate::core::id::CurveId;
use crate::core::track::{Movement, Selection, TrackTarget};

/// メッセージを送ってきたウィンドウに結び付いた[`Shell`]。
pub struct WindowShell {
    view: View,
    hwnd: HWND,
}

impl WindowShell {
    pub fn new(view: View, hwnd: HWND) -> Self {
        Self { view, hwnd }
    }
}

impl Shell for WindowShell {
    fn post(&self, view: View, command: &str, options: Value) {
        window::post(view, command, options);
    }

    fn view(&self) -> View {
        self.view
    }

    fn popup_menu(&self, items: &[MenuEntry]) -> Option<usize> {
        menu::popup(self.hwnd, items)
    }

    fn message_box(&self, text: &str, kind: MessageKind) -> bool {
        message_box(self.hwnd, text, kind)
    }

    fn input_box(
        &self,
        input: InputBox<'_>,
        submit: &mut dyn FnMut(&str) -> std::result::Result<(), Rejected>,
    ) {
        dialogs::input(self.hwnd, input, submit);
    }

    fn position_box(&self, input: PositionBox<'_>, submit: &mut dyn FnMut(Point)) {
        dialogs::position(self.hwnd, input, submit);
    }

    fn modifier_dialog(&self, curve: CurveId) {
        dialogs::modifiers(self.hwnd, curve);
    }

    fn preset_list_dialog(&self) {
        dialogs::preset_list(self.hwnd);
    }

    fn about_dialog(&self) {
        dialogs::about(self.hwnd);
    }

    fn update_dialog(&self) {
        dialogs::update(self.hwnd);
    }

    fn copy_text(&self, text: &str) -> bool {
        copy_text(self.hwnd, text)
            .inspect_err(|error| log::error!("failed to copy to the clipboard: {error}"))
            .is_ok()
    }

    fn open_url(&self, url: &str) {
        open_url(url);
    }

    fn choose_collection_to_import(&self, filter: FileFilter<'_>) -> Option<PathBuf> {
        file_dialog::open(self.hwnd, filter)
    }

    fn choose_export_target(
        &self,
        filter: FileFilter<'_>,
        omit_date_label: &str,
        indent_label: &str,
    ) -> Option<ExportTarget> {
        file_dialog::save_collection(self.hwnd, filter, omit_date_label, indent_label)
    }

    fn choose_image(&self, filter: FileFilter<'_>) -> Option<String> {
        let name = format!("{} ({})", filter.name, filter.pattern);
        let filter = FileFilter {
            name: &name,
            ..filter
        };
        let path = file_dialog::open(self.hwnd, filter)?;
        Some(path.to_string_lossy().into_owned())
    }

    fn choose_color(&self, initial: u32) -> Option<u32> {
        file_dialog::choose_color(self.hwnd, initial)
    }

    fn open_view(&self, view: View) {
        window::open_popup(view);
    }

    fn focus(&self) {
        window::focus(self.hwnd);
    }

    fn close(&self) {
        window::close(self.hwnd);
    }

    fn reload(&self) {
        window::reload(self.hwnd);
    }

    fn update_color_scheme(&self) {
        window::update_theme();
    }

    fn selected_tracks(&self) -> Option<Selection> {
        plugin::selected_tracks()
    }

    fn set_movement(&self, target: TrackTarget, movement: Movement) -> bool {
        plugin::set_movement(target, movement) > 0
    }

    fn redraw_preview(&self) {
        plugin::redraw_preview();
    }

    fn save_config(&self) {
        let host = host();
        let result = host.state.read(|state| state.save_config(&host.data_dir));
        if let Err(error) = result {
            log::error!("failed to save the config: {error}");
        }
    }
}

fn copy_text(owner: HWND, text: &str) -> Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()))?;
        let copy = || {
            let data = GlobalLock(memory).cast::<u16>();
            if data.is_null() {
                return Err(Error::from_thread());
            }
            data.copy_from_nonoverlapping(text.as_ptr(), text.len());
            // ロックの数が0になったときは、成功でも失敗と同じ値が返る
            let _ = GlobalUnlock(memory);

            OpenClipboard(Some(owner))?;
            let result = EmptyClipboard()
                .and_then(|()| SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0))));
            let _ = CloseClipboard();
            result
        };
        // 成功した場合は、メモリの所有権がクリップボードに移る
        copy().map(drop).inspect_err(|_| {
            let _ = GlobalFree(Some(memory));
        })
    }
}
