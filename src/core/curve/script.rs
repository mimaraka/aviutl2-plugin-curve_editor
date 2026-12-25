//! Luaスクリプトで値を計算するカーブ。

use serde_json::{Value, json};

use crate::core::geom::lerp;
use crate::core::id::{CurveId, next_id};
use crate::core::json::get_str;
use crate::core::script::{self, CurveSource};

pub const DEFAULT_SCRIPT: &str = "return (ed - st) * t + st";

#[derive(Debug)]
pub struct ScriptCurve {
    id: CurveId,
    pub locked: bool,
    script: String,
}

impl Default for ScriptCurve {
    fn default() -> Self {
        Self::new(DEFAULT_SCRIPT.to_owned())
    }
}

impl ScriptCurve {
    pub fn new(script: String) -> Self {
        Self {
            id: next_id(),
            locked: false,
            script,
        }
    }

    pub fn id(&self) -> CurveId {
        self.id
    }

    pub fn duplicate(&self) -> Self {
        Self {
            id: next_id(),
            locked: self.locked,
            script: self.script.clone(),
        }
    }

    pub fn assign(&mut self, other: &Self) {
        self.locked = other.locked;
        self.script.clone_from(&other.script);
    }

    pub fn script(&self) -> &str {
        &self.script
    }

    pub fn set_script(&mut self, script: String) {
        if !self.locked {
            self.script = script;
        }
    }

    pub fn clear(&mut self) {
        self.script = DEFAULT_SCRIPT.to_owned();
    }

    /// スクリプトがエラーになった場合は、直線の値を返す。
    pub fn value(&self, curves: &dyn CurveSource, progress: f64, start: f64, end: f64) -> f64 {
        script::evaluate(&self.script, curves, progress, start, end)
            .unwrap_or_else(|| lerp(start, end, progress))
    }

    pub fn to_json(&self) -> Value {
        json!({ "type": "script", "script": self.script })
    }

    pub fn from_json(data: &Value) -> Option<Self> {
        if get_str(data, "type")? != "script" {
            return None;
        }
        Some(Self::new(get_str(data, "script")?.to_owned()))
    }
}
