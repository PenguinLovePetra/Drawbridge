//! カードにしばらくマウスを乗せていると、横に出る詳しい内容。

use std::time::{Duration, Instant};

use gpui::{
    AnimationExt as _, AnyElement, App, Context, IntoElement, ParentElement as _, Styled as _,
    Task, Window, anchored, deferred, div, point, px,
};

use super::motion::entrance;
use super::{Anchor, surface};
use crate::ui::theme::theme;

/// 出るまでの時間。通り過ぎただけでは出さない。
const WAIT: Duration = Duration::from_millis(550);
/// 1枚見た直後に隣へ移ったときは、待たせない。
const WAIT_NEXT: Duration = Duration::from_millis(90);
const WIDTH: f32 = 272.;
const GAP: f32 = 14.;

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
        content: AnyElement,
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
            .child(content)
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
