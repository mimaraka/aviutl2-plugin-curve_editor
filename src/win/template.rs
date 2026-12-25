//! ダイアログのテンプレート。
//!
//! リソースコンパイラを使わずに、リソーススクリプトの`DIALOGEX`と同じ内容を
//! メモリ上に作る(形式は`DLGTEMPLATEEX`)。OSの機能は使わないので、どの環境でもテストできる。

const WS_POPUP: u32 = 0x8000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_GROUP: u32 = 0x0002_0000;
const WS_TABSTOP: u32 = 0x0001_0000;

const DS_FIXEDSYS: u32 = 0x08;
const DS_SETFONT: u32 = 0x40;
const DS_MODALFRAME: u32 = 0x80;

const BS_DEFPUSHBUTTON: u32 = 0x1;
const BS_AUTOCHECKBOX: u32 = 0x3;
const BS_GROUPBOX: u32 = 0x7;
const BS_AUTORADIOBUTTON: u32 = 0x9;
const SS_CENTER: u32 = 0x1;
const ES_MULTILINE: u32 = 0x4;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_READONLY: u32 = 0x800;
const ES_NUMBER: u32 = 0x2000;
const LBS_NOTIFY: u32 = 0x1;
const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
const CBS_DROPDOWN: u32 = 0x2;
const TBS_BOTH: u32 = 0x8;
const TBS_NOTICKS: u32 = 0x10;

const FONT_NAME: &str = "MS Shell Dlg";
const FONT_SIZE: u16 = 8;
const FONT_WEIGHT: u16 = 400;
const DEFAULT_CHARSET: u16 = 1;

/// 「OK」ボタンのID(`IDOK`)。
pub const OK: u16 = 1;
/// 「キャンセル」ボタンのID(`IDCANCEL`)。
pub const CANCEL: u16 = 2;
/// 操作の対象にならないコントロールのID(`IDC_STATIC`)。
pub const NO_ID: u16 = u16::MAX;

/// ダイアログの単位で表した位置と大きさ(左、上、幅、高さ)。
type Rect = [i16; 4];

#[derive(Debug, Clone, Copy)]
enum Class {
    Button,
    Edit,
    Static,
    ListBox,
    ComboBox,
    Named(&'static str),
}

#[derive(Debug)]
struct Control<'a> {
    class: Class,
    text: &'a str,
    id: u16,
    style: u32,
    rect: Rect,
}

#[derive(Debug)]
pub struct Template<'a> {
    caption: &'a str,
    size: [i16; 2],
    controls: Vec<Control<'a>>,
}

impl<'a> Template<'a> {
    pub fn new(caption: &'a str, size: [i16; 2]) -> Self {
        Self {
            caption,
            size,
            controls: Vec::new(),
        }
    }

    fn add(mut self, class: Class, text: &'a str, id: u16, style: u32, rect: Rect) -> Self {
        self.controls.push(Control {
            class,
            text,
            id,
            style,
            rect,
        });
        self
    }

    /// Enterキーで押される、既定のボタン。
    pub fn default_button(self, text: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Button, text, id, BS_DEFPUSHBUTTON | WS_TABSTOP, rect)
    }

    pub fn button(self, text: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Button, text, id, WS_TABSTOP, rect)
    }

    pub fn check_box(self, text: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Button, text, id, BS_AUTOCHECKBOX | WS_TABSTOP, rect)
    }

    pub fn radio_button(self, text: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Button, text, id, BS_AUTORADIOBUTTON, rect)
    }

    pub fn group_box(self, text: &'a str, rect: Rect) -> Self {
        self.add(Class::Button, text, NO_ID, BS_GROUPBOX, rect)
    }

    pub fn label(self, text: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Static, text, id, WS_GROUP, rect)
    }

    pub fn centered_label(self, text: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Static, text, id, SS_CENTER | WS_GROUP, rect)
    }

    pub fn edit(self, id: u16, rect: Rect) -> Self {
        let style = ES_AUTOHSCROLL | WS_BORDER | WS_TABSTOP;
        self.add(Class::Edit, "", id, style, rect)
    }

    /// 0以上の整数だけを入力できる欄。
    pub fn number_edit(self, id: u16, rect: Rect) -> Self {
        let style = ES_AUTOHSCROLL | ES_NUMBER | WS_BORDER | WS_TABSTOP;
        self.add(Class::Edit, "", id, style, rect)
    }

    /// 複数行の文章を表示する、編集できない欄。
    pub fn read_only_text(self, id: u16, rect: Rect) -> Self {
        let style = ES_MULTILINE
            | ES_AUTOHSCROLL
            | ES_READONLY
            | WS_VSCROLL
            | WS_HSCROLL
            | WS_BORDER
            | WS_TABSTOP;
        self.add(Class::Edit, "", id, style, rect)
    }

    pub fn list_box(self, id: u16, rect: Rect) -> Self {
        let style = LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | WS_VSCROLL | WS_BORDER | WS_TABSTOP;
        self.add(Class::ListBox, "", id, style, rect)
    }

    pub fn combo_box(self, id: u16, rect: Rect) -> Self {
        let style = CBS_DROPDOWN | WS_VSCROLL | WS_TABSTOP;
        self.add(Class::ComboBox, "", id, style, rect)
    }

    pub fn slider(self, id: u16, rect: Rect) -> Self {
        let class = Class::Named("msctls_trackbar32");
        self.add(class, "", id, TBS_BOTH | TBS_NOTICKS | WS_TABSTOP, rect)
    }

    /// `<a href="...">...</a>`の部分がリンクになる文章。
    pub fn link(self, markup: &'a str, id: u16, rect: Rect) -> Self {
        self.add(Class::Named("SysLink"), markup, id, WS_TABSTOP, rect)
    }

    /// `DLGTEMPLATEEX`のデータ。4バイト境界にそろえて置く必要があるので、`u32`の列で返す。
    pub fn build(&self) -> Vec<u32> {
        let mut data = Data::default();
        let style = DS_SETFONT | DS_MODALFRAME | DS_FIXEDSYS | WS_POPUP | WS_CAPTION | WS_SYSMENU;
        data.word(1);
        data.word(0xFFFF);
        data.dword(0);
        data.dword(0);
        data.dword(style);
        data.word(self.controls.len() as u16);
        data.words(&[0, 0, self.size[0] as u16, self.size[1] as u16]);
        // メニューとウィンドウクラスは既定のものを使う
        data.words(&[0, 0]);
        data.text(self.caption);
        data.words(&[FONT_SIZE, FONT_WEIGHT, DEFAULT_CHARSET << 8]);
        data.text(FONT_NAME);
        for control in &self.controls {
            data.align();
            data.dword(0);
            data.dword(0);
            data.dword(WS_CHILD | WS_VISIBLE | control.style);
            data.words(&control.rect.map(|value| value as u16));
            data.dword(match control.id {
                NO_ID => u32::MAX,
                id => id.into(),
            });
            match control.class {
                Class::Button => data.words(&[0xFFFF, 0x80]),
                Class::Edit => data.words(&[0xFFFF, 0x81]),
                Class::Static => data.words(&[0xFFFF, 0x82]),
                Class::ListBox => data.words(&[0xFFFF, 0x83]),
                Class::ComboBox => data.words(&[0xFFFF, 0x85]),
                Class::Named(name) => data.text(name),
            }
            data.text(control.text);
            data.word(0);
        }
        data.finish()
    }
}

#[derive(Default)]
struct Data(Vec<u16>);

impl Data {
    fn word(&mut self, value: u16) {
        self.0.push(value);
    }

    fn words(&mut self, values: &[u16]) {
        self.0.extend_from_slice(values);
    }

    fn dword(&mut self, value: u32) {
        self.words(&[value as u16, (value >> 16) as u16]);
    }

    fn text(&mut self, text: &str) {
        self.0.extend(text.encode_utf16());
        self.word(0);
    }

    fn align(&mut self) {
        if !self.0.len().is_multiple_of(2) {
            self.word(0);
        }
    }

    fn finish(mut self) -> Vec<u32> {
        self.align();
        self.0
            .as_chunks()
            .0
            .iter()
            .map(|&[low, high]| u32::from(low) | u32::from(high) << 16)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &[u16], position: &mut usize) -> String {
        let length = words[*position..]
            .iter()
            .position(|&word| word == 0)
            .unwrap();
        let text = String::from_utf16(&words[*position..*position + length]).unwrap();
        *position += length + 1;
        text
    }

    #[test]
    fn layout_follows_dlgtemplateex() {
        let data = Template::new("題名", [231, 74])
            .default_button("OK", OK, [119, 53, 50, 14])
            .label("説明", NO_ID, [7, 7, 217, 26])
            .slider(20, [7, 29, 96, 13])
            .build();
        let words: Vec<u16> = data
            .iter()
            .flat_map(|value| [*value as u16, (value >> 16) as u16])
            .collect();
        assert_eq!(words[..2], [1, 0xFFFF]);
        // DS_SETFONT | DS_MODALFRAME | DS_FIXEDSYS | WS_POPUP | WS_CAPTION | WS_SYSMENU
        assert_eq!(words[6..8], [0x00C8, 0x80C8]);
        assert_eq!(words[8..15], [3, 0, 0, 231, 74, 0, 0]);
        let mut position = 15;
        assert_eq!(text(&words, &mut position), "題名");
        assert_eq!(words[position..position + 3], [8, 400, 0x0100]);
        position += 3;
        assert_eq!(text(&words, &mut position), "MS Shell Dlg");

        let expected = [
            (0x5001_0001, [119, 53, 50, 14], 1, "OK"),
            (0x5002_0000, [7, 7, 217, 26], u32::MAX, "説明"),
            (0x5001_0018, [7, 29, 96, 13], 20, ""),
        ];
        for (index, (style, rect, id, label)) in expected.into_iter().enumerate() {
            position = position.next_multiple_of(2);
            let dword = |at: usize| u32::from(words[at]) | u32::from(words[at + 1]) << 16;
            assert_eq!(dword(position + 4), style);
            assert_eq!(words[position + 6..position + 10], rect);
            assert_eq!(dword(position + 10), id);
            position += 12;
            if index < 2 {
                assert_eq!(words[position], 0xFFFF);
                assert_eq!(words[position + 1], [0x80, 0x82][index]);
                position += 2;
            } else {
                assert_eq!(text(&words, &mut position), "msctls_trackbar32");
            }
            assert_eq!(text(&words, &mut position), label);
            assert_eq!(words[position], 0);
            position += 1;
        }
        assert_eq!(position.next_multiple_of(2), words.len());
    }
}
