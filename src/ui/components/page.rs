//! ページの骨組み。見出しは上端に留まり、中身はその下をくぐる。

use gpui::{
    App, Bounds, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, fill, linear_color_stop,
    linear_gradient, px, size,
};

use super::h_flex;
use super::scroll::{Scroll, scrollbar};
use crate::ui::theme::theme;
use crate::ui::{PAGE_MARGIN, TITLE_BAR_HEIGHT};

const HEADER_HEIGHT: f32 = 52.;
/// 見出しの下端。
pub const PAGE_TOP: f32 = TITLE_BAR_HEIGHT + HEADER_HEIGHT;
/// 見出しと中身の間。
pub const PAGE_GAP: f32 = 16.;
/// 中身が、ページの色へ溶けて消えるまでの長さ。
const FADE: f32 = 32.;

/// `scroll` があれば、見出しの後ろをページの色で覆う。境目を作らずに溶かすので、
/// カバーやカードの影が、見出しの端で切れて線に見えることがない。
pub fn page_header(content: impl IntoElement, scroll: Option<&Scroll>, cx: &App) -> Div {
    let page = theme(cx).page;
    let scroll = scroll.cloned();
    let veil = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        // 一番上にいるときは、何も重ねない。
        let scrolled = scroll.as_ref().map_or(0., Scroll::scrolled);
        let strength = (scrolled / FADE).clamp(0., 1.);
        if strength == 0. {
            return;
        }
        let height = area.size.height + px(FADE);
        // 塗りつぶしとぼかしを2枚に分けると、継ぎ目が線に見えることがある。
        let veil = linear_gradient(
            180.,
            linear_color_stop(page.opacity(strength), area.size.height / height),
            linear_color_stop(page.opacity(0.), 1.),
        );
        let bounds = Bounds::new(area.origin, size(area.size.width, height));
        window.paint_quad(fill(bounds, veil));
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(PAGE_TOP))
        // 下をくぐっているものを、押せないようにする。
        .block_mouse_except_scroll()
        // 中身より後に描くが、Tabキーでは先に選べるようにする。
        .tab_index(-1)
        .tab_group()
        .tab_stop(false)
        .child(canvas(|_, _, _| {}, veil).absolute().inset_0())
        .child(
            h_flex()
                .absolute()
                .top(px(TITLE_BAR_HEIGHT))
                .left_0()
                .right_0()
                .h(px(HEADER_HEIGHT))
                .px(px(PAGE_MARGIN))
                .child(content),
        )
}

/// 全体がスクロールするページ。
pub fn page(
    id: &'static str,
    scroll: &Scroll,
    header: impl IntoElement,
    content: impl IntoElement,
    cx: &App,
) -> Div {
    div()
        .relative()
        .size_full()
        .child(
            div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .track_scroll(scroll.handle())
                .pt(px(PAGE_TOP + PAGE_GAP))
                .child(content)
                .child(scroll.driver()),
        )
        .child(page_header(header, Some(scroll), cx))
        .child(scrollbar(id, scroll).below(PAGE_TOP))
}
