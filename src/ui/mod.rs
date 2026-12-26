mod activity;
mod anime;
mod components;
mod effects;
mod games;
mod icon;
mod memos;
mod settings;
mod shell;
#[cfg(test)]
mod tests;
mod theme;

pub use icon::Assets;
pub use shell::{AppView, ErrorView};

use gpui::{App, Window, px};

use crate::domain::Settings;

/// ウィンドウの操作と検索を置く、上端の帯。
const TITLE_BAR_HEIGHT: f32 = 64.;
/// ページの左右の余白。
const PAGE_MARGIN: f32 = 28.;

pub fn init(settings: &Settings, cx: &mut App) {
    theme::set_theme(settings, cx);
    effects::set_motion(settings.motion, cx);
    components::init(cx);
    shell::bind_keys(cx);
}

/// 狭いウィンドウでは、サイドバーをアイコンだけにする。
fn compact(window: &Window) -> bool {
    window.viewport_size().width < px(1040.)
}

/// ページの左端の位置。サイドバーの幅でもある。
fn page_left(window: &Window) -> f32 {
    if compact(window) { 64. } else { 208. }
}
