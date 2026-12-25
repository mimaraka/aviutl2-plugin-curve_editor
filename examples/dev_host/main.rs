//! WebUIをAviUtl2なしで動かすための、開発用のサーバー。
//!
//! 本物のWebUI(`ui/dist`)とRustの処理をつなぎ、通常のブラウザーで表示や操作を確かめられる。
//!
//! ```text
//! cd ui && npm ci && npm run build && cd ..
//! cargo run --example dev_host
//! ```
//!
//! メニューやダイアログは表示されない。ブラウザーのコンソールで`devAnswers.push(...)`として、
//! 先に答えを積んでおく。メニューには項目名、入力ダイアログには文字列、座標には`[x, y]`、
//! 確認のメッセージには真偽値を渡す。答えがなければキャンセルしたものとして扱う。
//! カーブを適用するときに`false`があれば、オブジェクトが選択されていないことにする。

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use curve_editor::app::{
    self, ExportTarget, FileFilter, InputBox, MenuEntry, MessageKind, PositionBox, Rejected, Shell,
    View,
};
use curve_editor::bridge::{Access, BridgeError, HostObject, HostValue, invoke};
use curve_editor::core::geom::Point;
use curve_editor::core::id::CurveId;
use curve_editor::core::keys::Modifiers;
use curve_editor::core::track::{EffectTracks, Movement, Selection, Track, TrackTarget};
use curve_editor::core::types::Language;
use curve_editor::state::{SharedState, State};
use serde_json::{Value, json};

const ADDRESS: &str = "127.0.0.1:8123";

struct Host {
    state: SharedState,
    data_dir: PathBuf,
    ui_dir: PathBuf,
    /// WebUIのウィンドウごとの、まだ届けていないメッセージ。
    outbox: Mutex<HashMap<&'static str, Vec<Value>>>,
}

struct DevShell<'a> {
    host: &'a Host,
    view: View,
    answers: RefCell<VecDeque<Value>>,
    log: RefCell<Vec<Value>>,
}

fn view_name(view: View) -> &'static str {
    match view {
        View::Main => "Main",
        View::SelectIdx => "SelectIdx",
        View::Preferences => "Preferences",
    }
}

fn parse_view(name: &str) -> View {
    match name {
        "SelectIdx" => View::SelectIdx,
        "Preferences" => View::Preferences,
        _ => View::Main,
    }
}

fn describe(items: &[MenuEntry]) -> Value {
    items
        .iter()
        .map(|item| {
            json!({
                "label": item.label,
                "kind": format!("{:?}", item.kind),
                "enabled": item.enabled,
                "checked": item.checked,
                "children": describe(&item.children),
            })
        })
        .collect()
}

fn find<'a>(items: &'a [MenuEntry], label: &str) -> Option<&'a MenuEntry> {
    items.iter().find_map(|item| {
        if item.label == label && item.enabled {
            Some(item)
        } else {
            find(&item.children, label)
        }
    })
}

impl DevShell<'_> {
    fn answer(&self) -> Option<Value> {
        self.answers.borrow_mut().pop_front()
    }

    fn text_answer(&self) -> Option<String> {
        self.answer()?.as_str().map(ToOwned::to_owned)
    }

    fn record(&self, name: &str, detail: Value) {
        self.log.borrow_mut().push(json!({ name: detail }));
    }
}

impl Shell for DevShell<'_> {
    fn post(&self, view: View, command: &str, options: Value) {
        let message = app::message(command, options);
        let mut outbox = self.host.outbox.lock().unwrap();
        outbox.entry(view_name(view)).or_default().push(message);
    }
    fn view(&self) -> View {
        self.view
    }
    fn popup_menu(&self, items: &[MenuEntry]) -> Option<usize> {
        self.record("menu", describe(items));
        find(items, &self.text_answer()?).map(|item| item.id)
    }
    fn message_box(&self, text: &str, kind: MessageKind) -> bool {
        self.record("message", json!([format!("{kind:?}"), text]));
        kind != MessageKind::Warning || self.answer() == Some(Value::Bool(true))
    }
    fn input_box(&self, input: InputBox<'_>, submit: &mut dyn FnMut(&str) -> Result<(), Rejected>) {
        self.record("input", json!([input.caption, input.prompt, input.text]));
        while let Some(text) = self.text_answer() {
            match submit(&text) {
                Ok(()) => return,
                Err(Rejected(error)) => self.record("rejected", json!(error)),
            }
        }
    }
    fn position_box(&self, input: PositionBox<'_>, submit: &mut dyn FnMut(Point)) {
        let pos = input.pos;
        self.record(
            "position",
            json!([input.caption, pos.x, pos.y, input.enable_x]),
        );
        if let Some(answer) = self.answer()
            && let (Some(x), Some(y)) = (answer[0].as_f64(), answer[1].as_f64())
        {
            submit(Point::new(x, y));
        }
    }
    fn modifier_dialog(&self, curve: CurveId) {
        self.record("modifier_dialog", json!(curve));
    }
    fn preset_list_dialog(&self) {
        self.record("preset_list_dialog", Value::Null);
    }
    fn about_dialog(&self) {
        self.record("about_dialog", Value::Null);
    }
    fn update_dialog(&self) {
        self.record("update_dialog", Value::Null);
    }
    fn copy_text(&self, text: &str) -> bool {
        self.record("copy", json!(text));
        true
    }
    fn open_url(&self, url: &str) {
        self.record("open_url", json!(url));
    }
    fn choose_collection_to_import(&self, filter: FileFilter<'_>) -> Option<PathBuf> {
        self.record("import", json!([filter.title, filter.name]));
        Some(self.text_answer()?.into())
    }
    fn choose_export_target(
        &self,
        filter: FileFilter<'_>,
        omit_date_label: &str,
        indent_label: &str,
    ) -> Option<ExportTarget> {
        let labels = json!([filter.title, filter.name, omit_date_label, indent_label]);
        self.record("export", labels);
        Some(ExportTarget {
            path: self.text_answer()?.into(),
            omit_date: false,
            indent: true,
        })
    }
    fn choose_image(&self, filter: FileFilter<'_>) -> Option<String> {
        self.record("image", json!([filter.title, filter.name]));
        self.text_answer()
    }
    fn choose_color(&self, initial: u32) -> Option<u32> {
        self.record("color", json!(initial));
        u32::try_from(self.answer()?.as_u64()?).ok()
    }
    fn open_view(&self, view: View) {
        self.record("open_view", json!(view_name(view)));
    }
    fn focus(&self) {}
    fn close(&self) {
        self.record("close", json!(view_name(self.view)));
    }
    fn reload(&self) {
        self.record("reload", Value::Null);
    }
    fn update_color_scheme(&self) {
        self.record("update_color_scheme", Value::Null);
    }
    /// 実際のAviUtl2の代わりに、見本のオブジェクトを選択していることにする。
    fn selected_tracks(&self) -> Option<Selection> {
        if self.answer() == Some(Value::Bool(false)) {
            return None;
        }
        let track = |name: &str| Track {
            name: name.to_owned(),
            label: name.to_owned(),
            applied: name == "拡大率",
            // 参照式を設定していることにする
            editable: name != "合成強度",
            group: match name {
                "X" | "Y" | "Z" => Some(("座標".to_owned(), 3)),
                _ => None,
            },
        };
        let effect = |name: &str, index, tracks: &[&str]| EffectTracks {
            name: name.to_owned(),
            label: name.to_owned(),
            index,
            is_output: name == "標準描画",
            locked: name == "縁取り",
            tracks: tracks.iter().map(|name| track(name)).collect(),
        };
        let drawing = [
            "X",
            "Y",
            "Z",
            "中心X",
            "中心Y",
            "中心Z",
            "X軸回転",
            "Y軸回転",
            "Z軸回転",
            "拡大率",
            "縦横比",
            "透明度",
            "合成強度",
        ];
        Some(Selection {
            objects: vec![1],
            effects: vec![
                effect("図形", 0, &["サイズ", "縦横比", "ライン幅"]),
                effect("標準描画", 0, &drawing),
                effect("ぼかし", 0, &["範囲", "縦横比", "光の強さ"]),
                effect("ぼかし", 1, &["範囲", "縦横比", "光の強さ"]),
                effect("縁取り", 0, &["サイズ", "ぼかし"]),
                effect(
                    "とても長い名前のスクリプト効果@配布元のフォルダー名",
                    0,
                    &[
                        "とても長い名前のパラメータの表示を確かめるための項目",
                        "Speed",
                    ],
                ),
            ],
        })
    }
    fn set_movement(&self, target: TrackTarget, movement: Movement) -> bool {
        self.record(
            "set_movement",
            json!([
                target.effect,
                target.effect_index,
                target.tracks,
                movement.name,
                movement.param,
            ]),
        );
        true
    }
    fn redraw_preview(&self) {
        self.record("redraw_preview", Value::Null);
    }
    fn save_config(&self) {
        let result = self
            .host
            .state
            .read(|state| state.save_config(&self.host.data_dir));
        self.record("save_config", json!(result.is_ok()));
    }
}

fn to_host_value(value: &Value) -> HostValue {
    match value {
        Value::Bool(value) => HostValue::Bool(*value),
        Value::Number(value) => value
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .map_or_else(
                || HostValue::Real(value.as_f64().unwrap_or(f64::NAN)),
                HostValue::Int,
            ),
        Value::String(value) => HostValue::Text(value.clone()),
        _ => HostValue::Empty,
    }
}

fn from_host_value(value: HostValue) -> Value {
    match value {
        HostValue::Empty => Value::Null,
        HostValue::Bool(value) => json!(value),
        HostValue::Int(value) => json!(value),
        HostValue::UInt(value) => json!(value),
        HostValue::Real(value) => json!(value),
        HostValue::Text(value) => json!(value),
        HostValue::Reals(value) => json!(value),
        HostValue::Ids(value) => json!(value),
        HostValue::Object(_) => unreachable!("handled by the caller"),
    }
}

/// `["editor", "graph"]`のような経路をたどり、最後のオブジェクトを返す。
fn resolve(state: &mut State, path: &[Value]) -> Option<HostObject> {
    let (root, rest) = path.split_first()?;
    let root = root.as_str()?;
    let mut object = HostObject::ROOTS.iter().find(|(name, _)| *name == root)?.1;
    for name in rest {
        let keys = Modifiers::default();
        match invoke(state, object, Access::Get, name.as_str()?, &[], keys) {
            Ok(HostValue::Object(child)) => object = child,
            _ => return None,
        }
    }
    Some(object)
}

fn call_host_object(host: &Host, request: &Value) -> Value {
    let access = match request["access"].as_str() {
        Some("get") => Access::Get,
        Some("put") => Access::Put,
        _ => Access::Call,
    };
    let flag = |name: &str| request["keys"][name].as_bool().unwrap_or(false);
    let keys = Modifiers {
        shift: flag("shift"),
        alt: flag("alt"),
        ctrl: flag("ctrl"),
    };
    let args: Vec<_> = request["args"]
        .as_array()
        .map(|args| args.iter().map(to_host_value).collect())
        .unwrap_or_default();
    let name = request["name"].as_str().unwrap_or_default();
    let result = host.state.write(|state| {
        let path = request["path"].as_array().map_or(&[][..], Vec::as_slice);
        let object = resolve(state, path).ok_or(BridgeError::UnknownMember)?;
        invoke(state, object, access, name, &args, keys)
    });
    match result {
        Ok(HostValue::Object(_)) => json!({ "object": true }),
        Ok(value) => json!({ "value": from_host_value(value) }),
        Err(error) => json!({ "error": format!("{error:?}") }),
    }
}

fn handle_request(host: &Host, path: &str, body: &[u8]) -> (u16, &'static str, Vec<u8>) {
    let json_reply = |value: Value| (200, "application/json", value.to_string().into_bytes());
    let request: Value = serde_json::from_slice(body).unwrap_or_default();
    let view = parse_view(request["view"].as_str().unwrap_or_default());
    match path {
        "/dev/invoke" => json_reply(call_host_object(host, &request)),
        "/dev/init" => json_reply(json!(
            host.state.read(|state| app::initial_messages(state, view))
        )),
        "/dev/poll" => {
            let mut outbox = host.outbox.lock().unwrap();
            json_reply(json!(outbox.remove(view_name(view)).unwrap_or_default()))
        }
        "/dev/message" => {
            let answers = request["answers"].as_array().cloned().unwrap_or_default();
            let shell = DevShell {
                host,
                view,
                answers: RefCell::new(answers.into()),
                log: RefCell::default(),
            };
            app::handle_message(&host.state, &shell, &request["message"]);
            json_reply(json!({ "log": shell.log.take(), "answers": shell.answers.take() }))
        }
        "/" | "/index.html" => match std::fs::read_to_string(host.ui_dir.join("index.html")) {
            Ok(html) => {
                let shim = format!("<head><script>{}</script>", include_str!("shim.js"));
                (200, "text/html", html.replacen("<head>", &shim, 1).into())
            }
            Err(error) => (500, "text/plain", format!("ui/dist: {error}").into()),
        },
        _ => {
            let file = Path::new(path.trim_start_matches('/'));
            let is_safe = file
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
            let content_type = match file.extension().and_then(|ext| ext.to_str()) {
                Some("js") => "text/javascript",
                Some("css") => "text/css",
                Some("ttf") => "font/ttf",
                _ => "application/octet-stream",
            };
            match std::fs::read(host.ui_dir.join(file)) {
                Ok(data) if is_safe => (200, content_type, data),
                _ => (404, "text/plain", Vec::new()),
            }
        }
    }
}

/// 1つの接続で複数の要求を順に受け付ける。
fn serve(host: &Host, stream: TcpStream) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let target = line.split(' ').nth(1).unwrap_or("/").to_owned();
        let path = target.split('?').next().unwrap_or("/");
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header)?;
            let Some((name, value)) = header.trim_end().split_once(':') else {
                break;
            };
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let (status, content_type, reply) = handle_request(host, path, &body);
        let header = format!(
            "HTTP/1.1 {status} -\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n",
            reply.len()
        );
        writer.write_all(&[header.into_bytes(), reply].concat())?;
    }
}

fn main() -> std::io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let data_dir = root.join("target/dev_host");
    std::fs::create_dir_all(&data_dir)?;
    let host = Arc::new(Host {
        state: SharedState::new(State::load(&data_dir, Language::Japanese)),
        data_dir,
        ui_dir: root.join("ui/dist"),
        outbox: Mutex::default(),
    });
    let listener = TcpListener::bind(ADDRESS)?;
    println!("http://{ADDRESS}/");
    for stream in listener.incoming().flatten() {
        let host = Arc::clone(&host);
        std::thread::spawn(move || serve(&host, stream));
    }
    Ok(())
}
