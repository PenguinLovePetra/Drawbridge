//! スクロール。マウスのホイールを回した分だけ、滑らかに進んで止まる。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    App, Bounds, CursorStyle, Div, ElementId, HitboxBehavior, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels,
    RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle, SharedString, SpringConfig, SpringState,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window, canvas, div,
    fill, point, px, size,
};

use crate::ui::theme::theme;

const WIDTH: f32 = 12.;
const MIN_THUMB: f32 = 32.;
/// ホイールの1行分で進む量。普通のマウスは、1目盛りで3行分を送ってくる。
const LINE: f32 = 36.;
/// 行き過ぎずに、およそ0.25秒で追いつく。
const FOLLOW: SpringConfig = SpringConfig::new(330., 36.4, 1.);

/// スクロールの位置と、そこへ向かう動き。
#[derive(Clone, Default)]
pub struct Scroll {
    handle: ScrollHandle,
    motion: Rc<RefCell<Option<Motion>>>,
}

struct Motion {
    spring: SpringState,
    target: f32,
    updated_at: Instant,
}

impl Scroll {
    pub fn of(list: &UniformListScrollHandle) -> Scroll {
        Scroll {
            handle: list.0.borrow().base_handle.clone(),
            motion: Rc::default(),
        }
    }

    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// 上端から進んだ量。
    pub fn scrolled(&self) -> f32 {
        -self.handle.offset().y.as_f32()
    }

    fn max(&self) -> f32 {
        self.handle.max_offset().y.as_f32()
    }

    pub fn jump_to(&self, scrolled: f32) {
        *self.motion.borrow_mut() = None;
        self.set(scrolled);
    }

    /// 動きは、`driver` を置いた場所が描かれるときに進む。
    pub fn glide_to(&self, scrolled: f32) {
        let mut motion = self.motion.borrow_mut();
        let motion = motion.get_or_insert_with(|| Motion {
            spring: SpringState {
                position: self.scrolled(),
                velocity: 0.,
            },
            target: 0.,
            updated_at: Instant::now(),
        });
        motion.target = scrolled.clamp(0., self.max());
    }

    fn set(&self, scrolled: f32) {
        self.handle
            .set_offset(point(self.handle.offset().x, px(-scrolled)));
    }

    /// 向かっている先。止まっていれば `None`。
    fn target(&self) -> Option<f32> {
        self.motion.borrow().as_ref().map(|motion| motion.target)
    }

    /// 時間を進める。動いていれば `true`。
    fn advance(&self, now: Instant, still: bool) -> bool {
        let mut state = self.motion.borrow_mut();
        let Some(motion) = state.as_mut() else {
            return false;
        };
        // つまみを引いたときなど、ほかの操作で動いたら、そちらに従う。
        if (motion.spring.position - self.scrolled()).abs() > 1. {
            *state = None;
            return false;
        }
        let elapsed = now.duration_since(motion.updated_at).as_secs_f32();
        motion.updated_at = now;
        motion.spring = FOLLOW.step(motion.spring, motion.target, elapsed);
        if still || FOLLOW.is_settled(motion.spring, motion.target, 0.3) {
            self.set(motion.target);
            *state = None;
        } else {
            self.set(motion.spring.position);
        }
        true
    }

    /// スクロールする要素の中に、最後の子として置く。
    /// 後に置いたものほど先にホイールを受け取るので、GPUIの、飛ぶように動く処理より前に働く。
    pub fn driver(&self) -> impl IntoElement + use<> {
        let (scroll, area) = (self.clone(), self.handle.clone());
        canvas(
            move |_, window, _| window.insert_hitbox(area.bounds(), HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                if scroll.advance(Instant::now(), cx.reduce_motion()) {
                    window.request_animation_frame();
                }
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    // タッチパッドは、はじめから滑らかな量を送ってくる。
                    let ScrollDelta::Lines(lines) = event.delta else {
                        return;
                    };
                    let turned = lines.y != 0. && !event.modifiers.shift;
                    if !phase.bubble() || !turned || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let moving = scroll.target();
                    let from = moving.unwrap_or_else(|| scroll.scrolled());
                    let to = (from - lines.y * LINE).clamp(0., scroll.max());
                    // 端まで来ていたら、外側のスクロールに譲る。
                    if to == from && moving.is_none() {
                        return;
                    }
                    cx.stop_propagation();
                    scroll.glide_to(to);
                    cx.notify(view);
                });
            },
        )
        .absolute()
        .size_0()
    }
}

/// 縦にスクロールする領域。高さは呼び出し側で決める。
pub fn scroll_area(id: &'static str, scroll: &Scroll, content: impl IntoElement) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .child(
            div()
                .id(id)
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(scroll.handle())
                .child(content)
                .child(scroll.driver()),
        )
        .child(scrollbar(id, scroll))
}

/// 右端に重ねるスクロールバー。普段は細く、マウスを乗せると太くなる。
pub fn scrollbar(id: &'static str, scroll: &Scroll) -> Scrollbar {
    Scrollbar {
        id: SharedString::from(format!("{id}-scrollbar")).into(),
        handle: scroll.handle().clone(),
        top: 0.,
    }
}

#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    handle: ScrollHandle,
    top: f32,
}

impl Scrollbar {
    /// 見出しの下から始める。
    pub fn below(mut self, top: f32) -> Scrollbar {
        self.top = top;
        self
    }
}

#[derive(Default)]
struct State {
    hovered: bool,
    /// ドラッグ中の、つまみの上端からカーソルまでの距離。
    grabbed: Option<Pixels>,
}

/// つまみの位置と、スクロール量の対応。
#[derive(Clone, Copy)]
struct Geometry {
    track: Bounds<Pixels>,
    thumb_height: Pixels,
    max: Pixels,
}

impl Geometry {
    fn new(track: Bounds<Pixels>, max: Pixels) -> Option<Geometry> {
        let height = track.size.height;
        (max > px(0.5) && height > px(MIN_THUMB)).then(|| Geometry {
            track,
            thumb_height: (height * (height / (height + max))).max(px(MIN_THUMB)),
            max,
        })
    }

    fn thumb_top(&self, scrolled: Pixels) -> Pixels {
        let room = self.track.size.height - self.thumb_height;
        self.track.top() + room * (scrolled / self.max).clamp(0., 1.)
    }

    fn scrolled(&self, thumb_top: Pixels) -> Pixels {
        let room = self.track.size.height - self.thumb_height;
        self.max * ((thumb_top - self.track.top()) / room).clamp(0., 1.)
    }
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| State::default());
        let color = theme(cx).text_secondary.opacity(0.55);
        let handle = self.handle;
        canvas(
            {
                let handle = handle.clone();
                move |bounds, window, _| {
                    // 中身の高さは、この直前の配置で決まったものを使う。
                    let geometry = Geometry::new(bounds, handle.max_offset().y)?;
                    let scrolled = -handle.offset().y;
                    let hitbox =
                        window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
                    Some((geometry, scrolled, hitbox))
                }
            },
            move |_, prepared, window, cx| {
                let Some((geometry, scrolled, hitbox)) = prepared else {
                    return;
                };
                let (hovered, grabbed) = {
                    let state = state.read(cx);
                    (state.hovered, state.grabbed)
                };
                let width = px(if hovered || grabbed.is_some() { 7. } else { 4. });
                let top = geometry.thumb_top(scrolled);
                let thumb = Bounds::new(
                    point(geometry.track.right() - width - px(3.), top),
                    size(width, geometry.thumb_height),
                );
                window.paint_quad(fill(thumb, color).corner_radii(width / 2.));
                window.set_cursor_style(CursorStyle::Arrow, &hitbox);

                window.on_mouse_event({
                    let (state, handle, hitbox) = (state.clone(), handle.clone(), hitbox.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble()
                            || event.button != MouseButton::Left
                            || !hitbox.is_hovered(window)
                        {
                            return;
                        }
                        cx.stop_propagation();
                        let y = event.position.y;
                        // つまみの外を押したら、そこへつまみの中央を移す。
                        let inside = y >= top && y <= top + geometry.thumb_height;
                        let grab = if inside {
                            y - top
                        } else {
                            geometry.thumb_height / 2.
                        };
                        let offset = -geometry.scrolled(y - grab);
                        handle.set_offset(point(handle.offset().x, offset));
                        state.update(cx, |state, cx| {
                            state.grabbed = Some(grab);
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event({
                    let state = state.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let over = hitbox.is_hovered(window);
                        if let Some(grab) = state.read(cx).grabbed {
                            let offset = -geometry.scrolled(event.position.y - grab);
                            handle.set_offset(point(handle.offset().x, offset));
                            state.update(cx, |_, cx| cx.notify());
                        } else if state.read(cx).hovered != over {
                            state.update(cx, |state, cx| {
                                state.hovered = over;
                                cx.notify();
                            });
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() && state.read(cx).grabbed.is_some() {
                        state.update(cx, |state, cx| {
                            state.grabbed = None;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .top(px(self.top))
        .bottom_0()
        .right_0()
        .w(px(WIDTH))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn scrolling_follows_the_wheel_and_yields_to_other_changes() {
        let scroll = Scroll::default();
        let start = Instant::now();
        let glide = |target: f32| {
            *scroll.motion.borrow_mut() = Some(Motion {
                spring: SpringState::default(),
                target,
                updated_at: start,
            });
        };
        let after = |ms| start + Duration::from_millis(ms);
        glide(100.);
        assert!(scroll.advance(after(50), false));
        assert!((1. ..99.).contains(&scroll.scrolled()));
        assert!(scroll.advance(after(1000), false));
        assert_eq!((scroll.scrolled(), scroll.target()), (100., None));

        // 途中でつまみを引いたら、元の行き先へは戻らない。
        scroll.jump_to(0.);
        glide(100.);
        scroll.advance(after(50), false);
        scroll.set(400.);
        assert!(!scroll.advance(after(60), false));
        assert_eq!((scroll.scrolled(), scroll.target()), (400., None));
    }
}
