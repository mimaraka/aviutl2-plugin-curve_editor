//! AviUtl2用イージング編集プラグイン「Curve Editor」。

pub mod app;
pub mod bridge;
pub mod core;
pub mod state;

#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "win/template.rs"]
mod template;
#[cfg(windows)]
mod win;
