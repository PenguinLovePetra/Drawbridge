use std::rc::Rc;

use gpui::{
    AnimationExt as _, AnyElement, App, Div, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, RenderOnce, Role, StatefulInteractiveElement as _,
    Styled as _, Transformation, Window, div, px, size,
};

use super::motion::pop;
use super::{CONTROL_HEIGHT, TestId as _, ValueHandler, h_flex};
use crate::domain::Stars;
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::theme;

/// 枠の色と、塗る色。
fn colors(cx: &App) -> [Hsla; 2] {
    let theme = theme(cx);
    let empty = match theme.has_solid_icons() {
        // 塗りつぶした星では、付けた星に見えない薄さにする。
        true => theme.text_secondary.opacity(0.28),
        false => theme.text_secondary,
    };
    [empty, theme.star]
}

/// 星1つ。枠の上に、塗った分だけを重ねる。
fn star(fill: f32, diameter: f32, scale: f32, [outline, filled]: [Hsla; 2]) -> Div {
    let layer = move |name: Icon, color: Hsla| {
        icon(name, diameter)
            .text_color(color)
            .with_transformation(Transformation::scale(size(scale, scale)))
            .absolute()
            .inset_0()
    };
    let paint = match fill {
        1. => Some(Icon::StarFilled),
        0. => None,
        _ => Some(Icon::StarHalf),
    };
    div()
        .relative()
        .flex_shrink_0()
        .size(px(diameter))
        .children((fill < 1.).then(|| layer(Icon::Star, outline)))
        .children(paint.map(|name| layer(name, filled)))
}

/// 値を示すだけの星。
pub fn stars(rating: Stars, diameter: f32, cx: &App) -> Div {
    let colors = colors(cx);
    h_flex()
        .gap(px(2.))
        .children((1..=Stars::COUNT).map(|ix| star(rating.fill(ix), diameter, 1., colors)))
}

/// 0.5刻みの評価。星の左半分で0.5になる。付けてある所をもう一度押すと、評価なしに戻る。
#[derive(IntoElement)]
pub struct Rating {
    id: &'static str,
    value: Stars,
    on_change: ValueHandler<Stars>,
}

impl Rating {
    pub fn new(
        id: &'static str,
        value: Stars,
        on_change: impl Fn(Stars, &mut Window, &mut App) + 'static,
    ) -> Rating {
        Rating {
            id,
            value,
            on_change: Rc::new(on_change),
        }
    }
}

impl RenderOnce for Rating {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state(self.id, cx, |_, _| None::<Stars>);
        let (ring, colors) = (theme(cx).focus_ring(), colors(cx));
        let value = self.value;
        let shown = hovered.read(cx).unwrap_or(value);
        let on_key = self.on_change.clone();
        let leave = hovered.clone();
        let half = |rating: Stars| {
            let on_change = self.on_change.clone();
            let hovered = hovered.clone();
            div()
                .id(usize::from(rating.halves()))
                .test_id(format!("{}-{}", self.id, rating.halves()))
                .cursor_pointer()
                .h_full()
                .flex_1()
                .on_mouse_move(move |_, _, cx| {
                    if *hovered.read(cx) != Some(rating) {
                        hovered.update(cx, |hovered, cx| {
                            *hovered = Some(rating);
                            cx.notify();
                        });
                    }
                })
                .on_click(move |_, window, cx| {
                    let next = if rating == value {
                        Stars::default()
                    } else {
                        rating
                    };
                    on_change(next, window, cx);
                })
        };
        let stars = (1..=Stars::COUNT).map(|ix| -> AnyElement {
            let fill = shown.fill(ix);
            let scale = if fill > 0. { 1. } else { 0.85 };
            let picture = div().with_spring(
                ("star", usize::from(ix)),
                pop(cx).to(scale),
                move |this, scale| this.child(star(fill, 22., scale, colors)),
            );
            div()
                .relative()
                .h(px(CONTROL_HEIGHT))
                .px(px(6.))
                .flex()
                .items_center()
                .child(picture)
                .child(
                    h_flex()
                        .absolute()
                        .inset_0()
                        .child(half(Stars::from_halves(ix * 2 - 1)))
                        .child(half(Stars::from_halves(ix * 2))),
                )
                .into_any_element()
        });
        let stars: Vec<_> = stars.collect();
        h_flex()
            .id(self.id)
            .role(Role::Slider)
            .aria_label("評価")
            .aria_numeric_value(f64::from(value.value()))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(f64::from(Stars::COUNT))
            .tab_index(0)
            .ml(px(-6.))
            .rounded(px(theme(cx).radius.control))
            .focus_visible(move |style| style.shadow(ring))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let halves = value.halves();
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => Stars::from_halves(halves.saturating_sub(1)),
                    "right" | "up" => Stars::from_halves(halves + 1),
                    "home" => Stars::default(),
                    "end" => Stars::MAX,
                    _ => return,
                };
                cx.stop_propagation();
                if next != value {
                    on_key(next, window, cx);
                }
            })
            .on_hover(move |inside, _, cx| {
                if !inside {
                    leave.update(cx, |hovered, cx| {
                        *hovered = None;
                        cx.notify();
                    });
                }
            })
            .children(stars)
            .child(
                div()
                    .w(px(32.))
                    .pl_1()
                    .text_color(theme(cx).text_secondary)
                    .children((shown > Stars::default()).then(|| format!("{:.1}", shown.value()))),
            )
    }
}
