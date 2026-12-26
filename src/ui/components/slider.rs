use gpui::{
    AnimationExt as _, App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Pixels, Render, Role, SharedString, SpringAnimation, SpringConfig,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, prelude::FluentBuilder as _,
    px, relative, white,
};

use super::motion::pop;
use super::{Anchor, CONTROL_HEIGHT, TestId as _, h_flex};
use crate::ui::theme::theme;

const THUMB: f32 = 22.;
/// つかんでいる間のつまみ。
const GRABBED_THUMB: f32 = 26.;

pub enum SliderEvent {
    /// 動かしている途中の値。
    Changed(u8),
    /// 離して決まった値。
    Committed(u8),
}

/// 0から100までを選ぶスライダー。
pub struct Slider {
    id: &'static str,
    label: SharedString,
    value: u8,
    dragging: bool,
    focus: FocusHandle,
    bounds: Anchor,
}

impl EventEmitter<SliderEvent> for Slider {}

impl Focusable for Slider {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Slider {
    pub fn new(
        id: &'static str,
        label: impl Into<SharedString>,
        value: u8,
        cx: &mut Context<Self>,
    ) -> Slider {
        Slider {
            id,
            label: label.into(),
            value,
            dragging: false,
            focus: cx.focus_handle().tab_stop(true),
            bounds: Anchor::default(),
        }
    }

    fn change(&mut self, value: u8, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value;
            cx.emit(SliderEvent::Changed(value));
            cx.notify();
        }
    }

    fn change_by_mouse(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.bounds.bounds();
        let travel = bounds.size.width - px(THUMB);
        let ratio = (x - bounds.left() - px(THUMB / 2.)) / travel;
        self.change((ratio.clamp(0., 1.) * 100.).round() as u8, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let value = match event.keystroke.key.as_str() {
            "left" | "down" => self.value.saturating_sub(1),
            "right" | "up" => (self.value + 1).min(100),
            "pagedown" => self.value.saturating_sub(10),
            "pageup" => (self.value + 10).min(100),
            "home" => 0,
            "end" => 100,
            _ => return,
        };
        cx.stop_propagation();
        if value != self.value {
            self.change(value, cx);
            cx.emit(SliderEvent::Committed(value));
        }
    }
}

impl Render for Slider {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let ratio = f32::from(self.value) / 100.;
        let ring = theme.focus_ring();
        let thumb = if self.dragging { GRABBED_THUMB } else { THUMB };
        let view = cx.entity();
        // つまみの外へ出てもドラッグを続けられるように、ウィンドウ全体で受ける。
        let drag = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moving = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        moving.update(cx, |this, cx| {
                            if this.dragging {
                                this.change_by_mouse(event.position.x, cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        view.update(cx, |this, cx| {
                            if std::mem::take(&mut this.dragging) {
                                cx.emit(SliderEvent::Committed(this.value));
                                cx.notify();
                            }
                        });
                    }
                });
            },
        );
        h_flex()
            .id(self.id)
            .test_id(self.id)
            .role(Role::Slider)
            .aria_label(self.label.clone())
            .aria_numeric_value(f64::from(self.value))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .track_focus(&self.focus)
            .tab_index(0)
            .rounded(px(theme.radius.control))
            .focus_visible(move |style| style.shadow(ring))
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.dragging = true;
                    this.change_by_mouse(event.position.x, cx);
                }),
            )
            .relative()
            .w_full()
            .cursor_pointer()
            .h(px(CONTROL_HEIGHT))
            .child(self.bounds.marker())
            .when(self.dragging, |this| this.child(drag.absolute()))
            .child(
                h_flex()
                    .relative()
                    .mx(px(THUMB / 2.))
                    .flex_1()
                    .h(px(6.))
                    .rounded(px(theme.radius.pill))
                    .bg(theme.groove)
                    .child(
                        div()
                            .h_full()
                            .rounded(px(theme.radius.pill))
                            .bg(theme.mark)
                            .with_spring("fill", follow().to(ratio), |this, ratio| {
                                this.w(relative(ratio.max(0.)))
                            }),
                    )
                    .child(
                        // 大きさが変わっても、中心が動かないようにする。
                        h_flex()
                            .absolute()
                            .size_0()
                            .justify_center()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .rounded(px(theme.radius.pill))
                                    .bg(white())
                                    .border_1()
                                    .border_color(theme.groove)
                                    .shadow(theme.shadow(8.))
                                    .with_spring("thumb-size", pop(cx).to(thumb), |this, size| {
                                        this.size(px(size))
                                    }),
                            )
                            .top(px(3.))
                            .with_spring("thumb", follow().to(ratio), |this, ratio| {
                                this.left(relative(ratio))
                            }),
                    ),
            )
    }
}

/// 溝を押したときは滑って移り、ドラッグ中は指に遅れない速さ。
fn follow() -> SpringAnimation {
    SpringAnimation::new(SpringConfig::new(1400., 75., 1.)).with_epsilon(0.0005)
}
