mod activity;
mod anime;
mod board;
mod components;
mod details;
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

use std::path::Path;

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

/// 中身がこれより広がると、目で追いにくい。余った分は左右の余白にする。
const CONTENT_MAX: f32 = 2400.;

/// カードを並べるページの、中身の幅。
fn content_width(window: &Window) -> f32 {
    let page = window.viewport_size().width.as_f32() - page_left(window);
    (page - PAGE_MARGIN * 2.).min(CONTENT_MAX)
}

/// カードを並べるページの、左右の余白。
fn page_margin(window: &Window) -> f32 {
    let page = window.viewport_size().width.as_f32() - page_left(window);
    ((page - content_width(window)) / 2.).floor()
}

/// ページの左端の位置。サイドバーの幅でもある。
fn page_left(window: &Window) -> f32 {
    if compact(window) { 64. } else { 208. }
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| {
        extensions
            .iter()
            .any(|name| extension.eq_ignore_ascii_case(name))
    })
}

/// カバーやボードに使える画像のファイルか。
fn is_picture(path: &Path) -> bool {
    has_extension(path, &["jpg", "jpeg", "png", "webp", "bmp", "gif"])
}
