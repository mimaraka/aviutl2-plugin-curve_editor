//! カーブの内部ID。
//!
//! カーブを新しく作るか複製するたびに、新しいIDを発行する。WebUIはこのIDでカーブを指定する。

use std::sync::atomic::{AtomicU32, Ordering};

pub type CurveId = u32;

static COUNTER: AtomicU32 = AtomicU32::new(1);

pub fn next_id() -> CurveId {
    COUNTER.fetch_add(1, Ordering::Relaxed)
}
