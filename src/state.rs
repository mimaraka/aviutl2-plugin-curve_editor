//! プラグイン全体の状態と、その保存。

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{PoisonError, RwLock};

use serde_json::Value;

use crate::core::config::{Config, CurveCodes};
use crate::core::curve::base::GraphBase;
use crate::core::curve::segment::Segment;
use crate::core::curve::{CurveMut, CurveRef, FindCurve};
use crate::core::editor::{Editor, elastic_base};
use crate::core::id::CurveId;
use crate::core::preset::Presets;
use crate::core::strings::Strings;
use crate::core::types::{EditMode, Language, SegmentType};
use crate::core::version::Version;

const CONFIG_FILE: &str = "config.json";
const PRESETS_FILE: &str = "presets.json";

/// 配布されている新しいバージョン。
#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    pub notes: String,
}

#[derive(Debug)]
pub struct State {
    /// 起動時の言語の文字列。言語の変更は次の起動から反映される。
    pub strings: Strings,
    pub editor: Editor,
    pub config: Config,
    pub presets: Presets,
    pub update: Option<Release>,
    /// カーブの選択ダイアログで編集する、一時的なカーブ。
    dialog_curves: [Segment; 3],
}

impl State {
    pub fn new(system_language: Language) -> Self {
        Self::build(Config::default(), system_language)
    }

    fn build(config: Config, system_language: Language) -> Self {
        let strings = Strings::load(config.preferences.language, system_language);
        let mut editor = Editor::default();
        // 読み取れないコードは無視され、既定の形のままになる
        editor.bezier.decode(config.curve_codes.bezier);
        editor.elastic.decode(config.curve_codes.elastic);
        editor.bounce.decode(config.curve_codes.bounce);
        Self {
            presets: Presets::new(&strings),
            strings,
            editor,
            config,
            update: None,
            dialog_curves: [
                Segment::with_type(GraphBase::unit(false), SegmentType::Bezier),
                Segment::with_type(elastic_base(false), SegmentType::Elastic),
                Segment::with_type(GraphBase::unit(false), SegmentType::Bounce),
            ],
        }
    }

    /// 保存された設定とプリセットを読み込む。ファイルがなければ既定の状態になる。
    pub fn load(dir: &Path, system_language: Language) -> Self {
        let config_json = read_json(&dir.join(CONFIG_FILE));
        let config = config_json
            .as_ref()
            .map_or_else(Config::default, Config::from_json);
        let mut state = Self::build(config, system_language);

        let presets_path = dir.join(PRESETS_FILE);
        if presets_path.exists() {
            let complete = read_json(&presets_path)
                .is_some_and(|data| state.presets.load_json(&data, &state.strings));
            if !complete {
                // 終了時に上書きすると、読み込めなかったプリセットが失われるため残しておく
                let backup = dir.join(format!("{PRESETS_FILE}.bak"));
                log::warn!(
                    "some presets could not be loaded; keeping {}",
                    backup.display()
                );
                if let Err(error) = fs::copy(&presets_path, &backup) {
                    log::error!("failed to back up the presets: {error}");
                }
            }
        }
        let list = config_json
            .as_ref()
            .and_then(|data| data.get("preset_list_config"));
        state.presets.load_list_json(list.unwrap_or(&Value::Null));
        state
    }

    pub fn save_config(&self, dir: &Path) -> io::Result<()> {
        let code = |mode| {
            self.editor
                .numeric(mode)
                .and_then(Segment::encode)
                .unwrap_or_default()
        };
        let codes = CurveCodes {
            bezier: code(EditMode::Bezier),
            elastic: code(EditMode::Elastic),
            bounce: code(EditMode::Bounce),
        };
        let data = self.config.to_json(codes, self.presets.list_to_json());
        write_file(&dir.join(CONFIG_FILE), &pretty(&data))
    }

    pub fn save_presets(&self, dir: &Path) -> io::Result<()> {
        write_file(&dir.join(PRESETS_FILE), &pretty(&self.presets.to_json()))
    }

    /// 選択ダイアログ用の一時的なカーブのID。
    pub fn dialog_curve_id(&self, segment_type: SegmentType) -> CurveId {
        self.dialog_curves
            .iter()
            .find(|curve| curve.segment_type() == segment_type)
            .map_or(0, Segment::id)
    }
}

impl FindCurve for State {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        self.editor
            .find(id)
            .or_else(|| self.dialog_curves.iter().find_map(|curve| curve.find(id)))
            .or_else(|| self.presets.find(id))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        self.editor
            .find_mut(id)
            .or_else(|| {
                self.dialog_curves
                    .iter_mut()
                    .find_map(|curve| curve.find_mut(id))
            })
            .or_else(|| self.presets.find_mut(id))
    }
}

/// UIのスレッドと、描画中にカーブの値を計算するスレッドで共有する状態。
///
/// ロックの範囲を短く保つため、クロージャを通してだけ触れるようにしている。
/// クロージャの中でダイアログを開いたり、AviUtl2やWebView2を呼び出したりしてはいけない。
#[derive(Debug)]
pub struct SharedState(RwLock<State>);

impl SharedState {
    pub fn new(state: State) -> Self {
        Self(RwLock::new(state))
    }

    pub fn read<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn write<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.0.write().unwrap_or_else(PoisonError::into_inner))
    }
}

fn pretty(data: &Value) -> String {
    serde_json::to_string_pretty(data).unwrap_or_default()
}

fn read_json(path: &Path) -> Option<Value> {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            log::error!("failed to read {}: {error}", path.display());
            return None;
        }
    };
    serde_json::from_slice(&text)
        .inspect_err(|error| log::error!("failed to parse {}: {error}", path.display()))
        .ok()
}

/// 書き込みの途中で終了しても元のファイルが壊れないように、別名で書いてから置き換える。
pub fn write_file(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::core::curve::Curve;
    use crate::core::curve::script::ScriptCurve;

    /// テストごとの一時フォルダ。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("curve_editor_{name}_{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_and_load() {
        let dir = TempDir::new("save_and_load");
        let mut state = State::load(&dir.0, Language::English);
        assert_eq!(state.presets.current_collection(), 1);
        state.config.edit_mode = EditMode::Elastic;
        assert!(state.editor.bezier.decode(-342375882));
        let collection = state.presets.create_collection("自作".into());
        state.presets.set_current_collection(collection);
        state
            .presets
            .add(Curve::Script(ScriptCurve::default()), "script".into());
        state.save_config(&dir.0).unwrap();
        state.save_presets(&dir.0).unwrap();

        let loaded = State::load(&dir.0, Language::English);
        assert_eq!(loaded.config.edit_mode, EditMode::Elastic);
        assert_eq!(loaded.editor.bezier.encode(), Some(-342375882));
        assert_eq!(loaded.presets.current_collection(), collection);
        assert_eq!(loaded.presets.presets().last().unwrap().name, "script");
        assert!(!dir.0.join("presets.json.bak").exists());
    }

    #[test]
    fn broken_files_are_kept() {
        let dir = TempDir::new("broken_files");
        fs::write(dir.0.join(PRESETS_FILE), "{ broken").unwrap();
        fs::write(dir.0.join(CONFIG_FILE), "[]").unwrap();
        let state = State::load(&dir.0, Language::English);
        assert_eq!(state.config.edit_mode, EditMode::Normal);
        state.save_presets(&dir.0).unwrap();
        let backup = fs::read_to_string(dir.0.join("presets.json.bak")).unwrap();
        assert_eq!(backup, "{ broken");
    }
}
