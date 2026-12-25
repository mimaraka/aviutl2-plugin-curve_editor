//! JSONの値を寛容に読み取るための補助関数。
//!
//! 数値の型の扱いは元のプラグイン(nlohmann::json)に合わせ、整数と浮動小数点数を相互に変換する。

use serde_json::Value;

pub fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}

pub fn as_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|v| v as i64))
            .or_else(|| n.as_f64().map(|v| v as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

pub fn get_f64(value: &Value, key: &str) -> Option<f64> {
    as_f64(value.get(key)?)
}

pub fn get_i32(value: &Value, key: &str) -> Option<i32> {
    Some(as_i64(value.get(key)?)? as i32)
}

pub fn get_u32(value: &Value, key: &str) -> Option<u32> {
    Some(as_i64(value.get(key)?)? as u32)
}

pub fn get_bool(value: &Value, key: &str) -> Option<bool> {
    value.get(key)?.as_bool()
}

pub fn get_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// `f32`の値を、そのまま`f64`に広げてJSONの数値にする。
pub fn from_f32(value: f32) -> Value {
    Value::from(f64::from(value))
}
