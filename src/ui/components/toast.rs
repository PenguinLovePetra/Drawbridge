use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt as _, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::motion::{ease_out, entrance, glide};
use super::{Anchor, Button, ButtonKind, Handler, surface, v_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::theme;

const LIFETIME: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(250);
/// 消えるときの動きの長さ。
const LEAVE: u64 = 220;
const LIMIT: usize = 3;
const GAP: f32 = 10.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Success,
    /// 見落とさないように、閉じるまで残す。
    Error,
}

/// 画面の右下に出る知らせ。
pub struct Toast {
    severity: Severity,
    message: SharedString,
    action: Option<(SharedString, Handler)>,
}

impl Toast {
    pub fn new(severity: Severity, message: impl Into<SharedString>) -> Toast {
        Toast {
            severity,
            message: message.into(),
            action: None,
        }
    }

    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Toast {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }
}

#[derive(Default)]
pub(super) struct Toasts {
    items: Vec<Shown>,
    next_id: usize,
    hovered: bool,
}

struct Shown {
    id: usize,
    toast: Toast,
    leaving: bool,
    bounds: Anchor,
    _timer: Task<()>,
}

impl Toasts {
    pub fn push(&mut self, toast: Toast, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        let timer = match toast.severity {
            Severity::Error => Task::ready(()),
            _ => cx.spawn(async move |this, cx| {
                let mut shown = Duration::ZERO;
                while shown < LIFETIME {
                    cx.background_executor().timer(TICK).await;
                    // 読んでいる間や、ボタンを押そうとしている間は消さない。
                    match this.read_with(cx, |this, _| this.hovered) {
                        Ok(false) => shown += TICK,
                        Ok(true) => {}
                        Err(_) => return,
                    }
                }
                this.update(cx, |this, cx| this.dismiss(id, cx)).ok();
            }),
        };
        let mut staying = self.items.iter().filter(|shown| !shown.leaving);
        if let Some(oldest) = staying.next().map(|shown| shown.id)
            && staying.count() + 1 >= LIMIT
        {
            self.dismiss(oldest, cx);
        }
        self.items.push(Shown {
            id,
            toast,
            leaving: false,
            bounds: Anchor::default(),
            _timer: timer,
        });
        cx.notify();
    }

    /// 横へ抜けていく動きを見せてから取り除く。
    fn dismiss(&mut self, id: usize, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return self.remove(id, cx);
        }
        if let Some(shown) = self.items.iter_mut().find(|shown| shown.id == id) {
            shown.leaving = true;
            shown._timer = cx.spawn(async move |this, cx| {
                let leave = Duration::from_millis(LEAVE);
                cx.background_executor().timer(leave).await;
                this.update(cx, |this, cx| this.remove(id, cx)).ok();
            });
            cx.notify();
        }
    }

    fn remove(&mut self, id: usize, cx: &mut Context<Self>) {
        self.items.retain(|shown| shown.id != id);
        if self.items.is_empty() {
            // 押したボタンごと消えると、マウスが離れたことが伝わらない。
            self.hovered = false;
        }
        cx.notify();
    }

    fn render_toast(&self, shown: &Shown, cx: &Context<Self>) -> gpui::AnyElement {
        let theme = theme(cx);
        let id = shown.id;
        let (glyph, color) = match shown.toast.severity {
            Severity::Info => (Icon::InfoFilled, theme.text_secondary),
            Severity::Success => (Icon::CheckmarkCircle, theme.success),
            Severity::Error => (Icon::ErrorCircle, theme.critical),
        };
        let band = match shown.toast.severity {
            Severity::Info => theme.accent,
            _ => color,
        };
        let action = shown.toast.action.clone().map(|(label, handler)| {
            Button::new(("toast-action", id))
                .label(label)
                .disabled(shown.leaving)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dismiss(id, cx);
                    let handler = handler.clone();
                    window.defer(cx, move |window, cx| handler(window, cx));
                }))
        });
        let toast = surface(theme.flyout, theme.radius.card, 32., cx)
            .flex()
            .items_center()
            .id(id)
            .role(Role::Alert)
            .occlude()
            .w(px(380.))
            .min_h(px(56.))
            .mt(px(GAP))
            .pl_4()
            .pr(px(10.))
            .py(px(10.))
            .gap_3()
            .child(shown.bounds.marker())
            .when(theme.is_survey(), |this| {
                // 種類が分かる色の帯を、左の端に付ける。
                this.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(4.))
                        .bg(band),
                )
            })
            .child(icon(glyph, 20.).text_color(color))
            .child(div().flex_1().min_w_0().child(shown.toast.message.clone()))
            .children(action)
            .child(
                Button::new(("toast-close", id))
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::Dismiss)
                    .tooltip("閉じる")
                    .on_click(cx.listener(move |this, _, _, cx| this.dismiss(id, cx))),
            );
        if shown.leaving {
            // 空いた場所は、上の知らせが降りてきて埋める。
            let height = shown.bounds.bounds().size.height + px(GAP);
            let leave = entrance(LEAVE).with_easing(ease_out);
            return toast
                .with_animation(("toast-out", id), leave, move |this, t| {
                    this.opacity(1. - t).left(px(48. * t)).mb(-height * t)
                })
                .into_any_element();
        }
        toast
            .with_spring(
                ("toast-in", id),
                glide(cx).to(0.).from(72.),
                |this, offset| {
                    this.top(px(offset))
                        .opacity((1. - offset / 72.).clamp(0., 1.))
                },
            )
            .into_any_element()
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("toasts")
            .absolute()
            .right(px(20.))
            .bottom(px(20.))
            .on_hover(cx.listener(|this, hovered: &bool, _, _| this.hovered = *hovered))
            .children(self.items.iter().map(|shown| self.render_toast(shown, cx)))
    }
}
