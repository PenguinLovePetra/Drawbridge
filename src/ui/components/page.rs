//! ページの骨組み。見出しは上端に留まり、中身はその下をくぐる。

use gpui::{
    App, Bounds, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    Stateful, StatefulInteractiveElement as _, Styled as _, Svg, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, px, size,
};

use super::scroll::{Scroll, scrollbar};
use super::{Anchor, TestId as _, glass, h_flex, heading_mark, v_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};
use crate::ui::{TITLE_BAR_HEIGHT, page_margin};

const HEADER_HEIGHT: f32 = 52.;
/// 見出しの下端。
pub const PAGE_TOP: f32 = TITLE_BAR_HEIGHT + HEADER_HEIGHT;
/// 見出しと中身の間。
pub const PAGE_GAP: f32 = 16.;
/// 中身が、ページの色へ溶けて消えるまでの長さ。
const FADE: f32 = 32.;

/// `scroll` があれば、見出しの後ろをページの色で覆う。境目を作らずに溶かすので、
/// カバーやカードの影が、見出しの端で切れて線に見えることがない。
pub fn page_header(
    content: impl IntoElement,
    scroll: Option<&Scroll>,
    margin: f32,
    cx: &App,
) -> Div {
    let page = theme(cx).page;
    let glass = theme(cx).is_glass();
    let strength = scroll.map_or(0., |scroll| (scroll.scrolled() / FADE).clamp(0., 1.));
    // 地が1色ではないので、色では溶かせない。くぐる中身を、ガラスのようにぼかす。
    let dissolve = glass::veil(PAGE_TOP, FADE, strength, cx);
    let scroll = scroll.filter(|_| !glass).cloned();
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
        .children(dissolve)
        .child(
            h_flex()
                .absolute()
                .top(px(TITLE_BAR_HEIGHT))
                .left_0()
                .right_0()
                .h(px(HEADER_HEIGHT))
                .px(px(margin))
                .child(content),
        )
}

/// 押すとメニューが開く、一覧の見出し。
pub fn title_menu(
    title: &'static str,
    glyph: Option<Svg>,
    open: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let theme = theme(cx);
    let anchor = Anchor::default();
    let (hover, ring) = (theme.control, theme.focus_ring());
    let marker = anchor.marker();
    h_flex()
        .id("status")
        .test_id("status")
        .role(Role::Button)
        .aria_label(format!("{title}。押すとステータスを選べます"))
        .tab_index(0)
        .cursor_pointer()
        .relative()
        .font(theme.display.clone())
        .title()
        .flex_shrink_0()
        .h(px(40.))
        .gap_2()
        .px(px(10.))
        .ml(px(-10.))
        .rounded(px(theme.radius.control))
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.shadow(ring))
        .on_click(move |_, window, cx| open(anchor.bounds(), window, cx))
        .child(marker)
        .children(heading_mark(cx))
        .children(glyph)
        .child(title)
        .child(icon(Icon::ChevronDown, 16.).text_color(theme.text_secondary))
}

/// 全体がスクロールするページ。
pub fn page(
    id: &'static str,
    scroll: &Scroll,
    header: impl IntoElement,
    content: impl IntoElement,
    window: &Window,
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
                .child(
                    // 中身が短くても、カードを画面の下まで伸ばせるようにする。
                    v_flex().min_h_full().child(content),
                )
                .child(scroll.driver()),
        )
        .child(page_header(header, Some(scroll), page_margin(window), cx))
        .child(scrollbar(id, scroll).below(PAGE_TOP))
}
