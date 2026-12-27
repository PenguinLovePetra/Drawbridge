//! カードにしばらくマウスを乗せていると、横に出る詳しい内容。

use std::time::{Duration, Instant};

use gpui::{
    AnimationExt as _, App, Context, IntoElement, ParentElement as _, SharedString, Styled as _,
    Svg, Task, Window, anchored, deferred, div, point, prelude::FluentBuilder as _, px,
};

use super::motion::{Sweep, entrance, sweep};
use super::{Anchor, TestId as _, h_flex, stars, surface, v_flex};
use crate::domain::Stars;
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

/// 出るまでの時間。通り過ぎただけでは出さない。
const WAIT: Duration = Duration::from_millis(550);
/// 1枚見た直後に隣へ移ったときは、待たせない。
const WAIT_NEXT: Duration = Duration::from_millis(90);
const WIDTH: f32 = 272.;
const GAP: f32 = 14.;

/// 開かなくても、評価や最後のメモまで分かるようにした内容。ないものは書かない。
pub struct Summary {
    pub title: SharedString,
    pub glyph: Svg,
    pub status: &'static str,
    pub rating: Stars,
    pub facts: Vec<(Icon, String)>,
    pub memo: Option<SharedString>,
}

impl Summary {
    fn render(self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let facts = self.facts.into_iter().map(|(glyph, text)| {
            h_flex()
                .gap_2()
                .child(icon(glyph, 16.).text_color(theme.text_secondary))
                .child(text)
        });
        v_flex()
            .test_id("peek")
            .gap(px(10.))
            .child(div().body_strong().line_clamp(3).child(self.title))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.glyph)
                    .child(self.status)
                    .child(div().flex_1())
                    .when(self.rating > Stars::default(), |this| {
                        this.child(stars(self.rating, 15., cx))
                    }),
            )
            .children(facts)
            .children(self.memo.map(|memo| {
                div()
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(theme.divider)
                    .text_color(theme.text_secondary)
                    .line_clamp(4)
                    .child(memo)
            }))
    }
}

#[derive(Default)]
pub struct Peek {
    /// 乗っているカードの内容を出すまでの待ち時間。捨てると止まる。
    waiting: Option<Task<()>>,
    shown: Option<Anchor>,
    closed_at: Option<Instant>,
    /// これまでに出した回数。動きを見分けるために数える。
    count: usize,
}

impl Peek {
    /// カードに乗った。`show` で、見せる内容を用意する。
    pub fn wait<V: 'static>(
        &mut self,
        place: Anchor,
        cx: &mut Context<V>,
        peek: impl Fn(&mut V) -> &mut Peek + 'static,
        show: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    ) {
        let next = self.shown.is_some()
            || self
                .closed_at
                .is_some_and(|closed| closed.elapsed() < WAIT_NEXT * 3);
        self.close();
        let delay = if next { WAIT_NEXT } else { WAIT };
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                let shown = peek(this);
                shown.shown = Some(place);
                shown.count += 1;
                show(this, cx);
                cx.notify();
            })
            .ok();
        }));
    }

    pub fn close(&mut self) {
        self.waiting = None;
        if self.shown.take().is_some() {
            self.closed_at = Some(Instant::now());
        }
    }

    /// 右に、入りきらなければ左に出す。マウスの邪魔はしない。
    pub fn render(
        &self,
        summary: Summary,
        window: &Window,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let card = self.shown.as_ref()?.bounds();
        let theme = theme(cx);
        let right = card.right() + px(GAP + WIDTH + 12.) <= window.viewport_size().width;
        let (corner, x, side) = match right {
            true => (gpui::Anchor::TopLeft, card.right() + px(GAP), -1.),
            false => (gpui::Anchor::TopRight, card.left() - px(GAP), 1.),
        };
        let content = surface(theme.flyout, theme.radius.flyout, 22., cx)
            .w(px(WIDTH))
            .p_4()
            .child(summary.render(cx))
            .children(sweep(
                ("peek-sweep", self.count),
                Sweep::Down,
                theme.flyout,
                theme.radius.flyout,
                cx,
            ))
            .with_animation(("peek", self.count), entrance(260), move |this, t| {
                // カードの側から、すっと出てくる。
                this.opacity(t).left(px(side * 14. * (1. - t)))
            });
        Some(deferred(
            anchored()
                .position(point(x, card.top()))
                .anchor(corner)
                .snap_to_window_with_margin(px(12.))
                .child(div().child(content)),
        ))
    }
}
