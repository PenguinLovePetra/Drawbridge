//! 動き。値を変えるだけで、いまの位置から新しい位置へ滑らかに続く。
//!
//! 設定かWindowsで動きが止められているときは、すべて最後の状態を直接描く。

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationElement, AnimationExt as _, AnyElement, App, Bounds, BoxShadow, Div,
    ElementId, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, Size, SpringAnimation, SpringConfig, SpringState, Styled, Window,
    canvas, div, fill, point, prelude::FluentBuilder as _, px, size, transparent_black, white,
};

use super::glass::gleam;
use super::{Anchor, h_flex};
use crate::ui::theme::theme;

/// つまみやカードの移動。行き過ぎずにすっと止まる。
const GLIDE: SpringConfig = SpringConfig::new(420., 36., 1.);
/// 星やチェックが付いたとき。少し弾む。
const POP: SpringConfig = SpringConfig::new(520., 20., 1.);
/// 数字の回転。およそ0.6秒で止まる。
const ROLL: SpringConfig = SpringConfig::new(110., 19., 1.);

/// カバーやボードが、画面の間を飛ぶ時間（ミリ秒）。
pub const FLIGHT: u64 = 480;

/// スタイルに合わせて、速さと弾み方を変える。
fn tuned(spring: SpringConfig, cx: &App) -> SpringConfig {
    let theme = theme(cx);
    let motion = theme.style.motion;
    let stiffness = spring.stiffness * motion.speed * motion.speed;
    let damping = spring.damping * motion.speed / motion.bounce;
    // これより強く抑えれば、行き過ぎることがない。
    let still = 2. * (stiffness * spring.mass).sqrt();
    let damping = if theme.scans() {
        damping.max(still)
    } else {
        damping
    };
    SpringConfig::new(stiffness, damping, spring.mass)
}

pub fn glide(cx: &App) -> SpringAnimation {
    SpringAnimation::new(glide_spring(cx))
}

pub fn glide_spring(cx: &App) -> SpringConfig {
    tuned(GLIDE, cx)
}

pub fn pop(cx: &App) -> SpringAnimation {
    SpringAnimation::new(pop_spring(cx))
}

pub fn pop_spring(cx: &App) -> SpringConfig {
    tuned(POP, cx)
}

/// 最初に速く、止まるときはゆっくり。
pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(4)
}

pub fn entrance(milliseconds: u64) -> Animation {
    Animation::new(Duration::from_millis(milliseconds)).with_easing(ease_out)
}

/// 紙をめくるように、中身が丸ごと入れ替わる動き。
pub fn turning(cx: &App) -> Animation {
    let length = if theme(cx).scans() { 240 } else { 460 };
    Animation::new(Duration::from_millis(length)).with_easing(|t| 1. - (1. - t).powi(3))
}

/// 下から浮き上がって現れる。`delay` をずらして並べると、波のように順に現れる。
/// 走査するスタイルでは、左から滑り込む。
pub fn rise<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    delay: u64,
    cx: &App,
) -> AnimationElement<E> {
    let scans = theme(cx).scans();
    let length: u64 = if scans { 240 } else { 360 };
    let total = (delay + length) as f32;
    let progress = move |t: f32| ((t * total - delay as f32) / length as f32).clamp(0., 1.);
    let animation = Animation::new(Duration::from_millis(delay + length))
        .with_easing(move |t| ease_out(progress(t)));
    element.with_animation(id, animation, move |this, t| {
        // 透けている間は、面の後ろの影が見えてくすむので、先に濃くする。
        let this = this.opacity((t * 2.).min(1.));
        match scans {
            true => this.left(px(-22. * (1. - t))),
            false => this.top(px(16. * (1. - t))),
        }
    })
}

/// `sweep` が進む向き。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sweep {
    Right,
    Down,
}

/// 走査するスタイルで、面を覆う幕が、明るい線を先頭にして引いていく。面の最後の子として置く。
/// 水滴のように動くスタイルでは、代わりに光が通り抜ける。
/// `color` は、覆う面と同じ色にする。
pub fn sweep(
    id: impl Into<ElementId>,
    way: Sweep,
    color: Hsla,
    radius: f32,
    cx: &App,
) -> Option<AnyElement> {
    const EDGE: f32 = 3.;
    let theme = theme(cx);
    if cx.reduce_motion() {
        return None;
    }
    if theme.flows() {
        // 角の丸くない面は、ページ全体を覆う幕。ガラスではない。
        return (radius > 0.).then(|| gleam(id, radius, cx)).flatten();
    }
    if !theme.scans() {
        return None;
    }
    let accent = theme.accent;
    let length = if way == Sweep::Right { 320 } else { 220 };
    let paint = move |area: Bounds<Pixels>, t: f32, window: &mut Window| {
        let (size, near) = (area.size, |length: Pixels| length * t);
        let (from, edge) = match way {
            Sweep::Right => (
                point(near(size.width), px(0.)),
                gpui::size(px(EDGE), size.height),
            ),
            Sweep::Down => (
                point(px(0.), near(size.height)),
                gpui::size(size.width, px(EDGE)),
            ),
        };
        let from = area.origin + from;
        let rest = Bounds::from_corners(from, area.bottom_right());
        window.paint_quad(fill(rest, color).corner_radii(px(radius)));
        window.paint_quad(fill(Bounds::new(from, edge), accent.opacity(1. - t * t)));
    };
    let animation = Animation::new(Duration::from_millis(length)).with_easing(ease_out);
    let veil = div().absolute().inset_0().overflow_hidden();
    let veil = veil.with_animation(id, animation, move |this, t| match t < 1. {
        true => this.child(
            canvas(
                |_, _, _| {},
                move |area, _, window, _| paint(area, t, window),
            )
            .size_full(),
        ),
        false => this,
    });
    Some(veil.into_any_element())
}

/// 選ばれているものの下へ滑っていく面。並んだ項目より先に、同じ親へ置く。
#[derive(IntoElement)]
pub struct Glider {
    id: ElementId,
    target: Option<Target>,
    color: Hsla,
    shape: Shape,
    radius: Option<f32>,
    barred: bool,
}

/// 親の場所から、行き先の場所を求める。
type Target = Box<dyn Fn(Bounds<Pixels>) -> Bounds<Pixels>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Fill,
    Raised,
    Line,
    Ring,
}

/// 左、上、幅、高さ。
type Edges<T> = [T; 4];

struct Gliding {
    edges: Edges<SpringState>,
    target: Edges<f32>,
    updated_at: Instant,
    /// 親の大きさ。
    area: Size<Pixels>,
}

impl Glider {
    pub fn new(id: impl Into<ElementId>, target: Option<Anchor>, color: Hsla) -> Glider {
        let target = target.map(|target| -> Target { Box::new(move |_| target.bounds()) });
        Glider {
            id: id.into(),
            target,
            color,
            shape: Shape::Fill,
            radius: None,
            barred: false,
        }
    }

    /// 項目ではなく、親の中の決まった場所へ滑る。
    pub fn to(
        id: impl Into<ElementId>,
        target: impl Fn(Bounds<Pixels>) -> Bounds<Pixels> + 'static,
        color: Hsla,
    ) -> Glider {
        Glider {
            target: Some(Box::new(target)),
            ..Glider::new(id, None, color)
        }
    }

    /// 走査するスタイルでは、左の端に選択の色の帯を付ける。メニューの行で使う。
    pub fn barred(mut self) -> Glider {
        self.barred = true;
        self
    }

    pub fn rounded(mut self, radius: f32) -> Glider {
        self.radius = Some(radius);
        self
    }

    /// 塗らずに、縁だけを描く。項目より後に置く。
    pub fn ring(mut self) -> Glider {
        self.shape = Shape::Ring;
        self
    }

    /// 溝から浮いたつまみにする。
    pub fn raised(mut self) -> Glider {
        self.shape = Shape::Raised;
        self
    }

    /// 項目に敷く代わりに、親の左端に縦の線を引く。
    pub fn line(mut self) -> Glider {
        self.shape = Shape::Line;
        self
    }
}

impl Gliding {
    /// 時間を進めて、いまの位置と、まだ動いているかを返す。
    fn advance(
        &mut self,
        target: Edges<f32>,
        spring: SpringConfig,
        now: Instant,
        still: bool,
    ) -> (Edges<f32>, bool) {
        let elapsed = now.duration_since(self.updated_at).as_secs_f32();
        self.updated_at = now;
        let mut moving = false;
        for (ix, edge) in self.edges.iter_mut().enumerate() {
            // 経過した時間は、これまでの行き先へ向かっていた分。
            *edge = spring.step(*edge, self.target[ix], elapsed);
            if still || spring.is_settled(*edge, target[ix], 0.1) {
                *edge = SpringState {
                    position: target[ix],
                    velocity: 0.,
                };
            } else {
                moving = true;
            }
        }
        self.target = target;
        (self.edges.map(|edge| edge.position), moving)
    }
}

/// `speed` は、横と縦の速さ。
fn stretched(bounds: Bounds<Pixels>, [across, down]: [f32; 2]) -> Bounds<Pixels> {
    let length = |speed: f32| (speed * 0.022).min(34.);
    let (across, down) = (length(across), length(down));
    let thin = |side: Pixels, by: f32| px((by * 0.22).min(side.as_f32() * 0.22));
    let bigger = size(
        bounds.size.width + px(across) - thin(bounds.size.width, down),
        bounds.size.height + px(down) - thin(bounds.size.height, across),
    );
    Bounds::centered_at(bounds.center(), bigger)
}

impl RenderOnce for Glider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| None::<Gliding>);
        let theme = theme(cx);
        let shadow = (self.shape == Shape::Raised).then(|| theme.shadow(6.));
        let line = (self.shape == Shape::Line).then_some(theme.style.indicator);
        let radius = match line {
            Some(line) if line.rounded => px(line.width / 2.),
            Some(_) => px(0.),
            None => px(self.radius.unwrap_or(theme.radius.control)),
        };
        let spring = tuned(GLIDE, cx);
        let color = self.color;
        let flows = theme.flows();
        let bar = (self.barred && theme.scans()).then_some(theme.accent);
        canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                // 項目の場所はこの直前の配置で決まっているので、1フレームも遅れない。
                let Some(target) = self.target.as_ref().map(|target| target(area)) else {
                    state.update(cx, |state, _| *state = None);
                    return;
                };
                let origin = target.origin - area.origin;
                let target = [
                    origin.x.as_f32(),
                    origin.y.as_f32(),
                    target.size.width.as_f32(),
                    target.size.height.as_f32(),
                ];
                let still = cx.reduce_motion();
                let (([x, y, width, height], moving), stretch, speed) =
                    state.update(cx, |state, _| {
                        let now = Instant::now();
                        let gliding = state.get_or_insert_with(|| Gliding {
                            edges: target.map(|position| SpringState {
                                position,
                                velocity: 0.,
                            }),
                            target,
                            updated_at: now,
                            area: area.size,
                        });
                        // 親の大きさが変わったときは、項目を追いかけずに、その場で合わせる。
                        let resized = std::mem::replace(&mut gliding.area, area.size) != area.size;
                        let still = still || resized;
                        let stretch = (gliding.edges[1].velocity.abs() * 0.02).min(60.);
                        let speed = [0, 1].map(|ix| gliding.edges[ix].velocity.abs());
                        (gliding.advance(target, spring, now, still), stretch, speed)
                    });
                let bounds = match line {
                    None => Bounds::new(
                        area.origin + point(px(x), px(y)),
                        size(px(width), px(height)),
                    ),
                    // 動いている間は、速さの分だけ伸びる。
                    Some(line) => {
                        let length = height * line.length + if moving { stretch } else { 0. };
                        Bounds::new(
                            area.origin + point(px(0.), px(y + (height - length) / 2.)),
                            size(px(line.width), px(length)),
                        )
                    }
                };
                // 水滴のように、進む向きへ伸びて、その分だけ細くなる。
                let bounds = match flows && moving && line.is_none() {
                    true => stretched(bounds, speed),
                    false => bounds,
                };
                if let Some(shadow) = &shadow {
                    window.paint_drop_shadows(bounds, radius.into(), shadow);
                }
                let mut face = fill(bounds, color).corner_radii(radius);
                if self.shape == Shape::Ring {
                    face = face.border_widths(px(2.)).border_color(color);
                    face.background = transparent_black().into();
                }
                window.paint_quad(face);
                if flows && line.is_none() && self.shape != Shape::Ring {
                    let glint = |down: f32, alpha: f32| {
                        BoxShadow::new(px(0.), px(down), white().opacity(alpha))
                            .blur_radius(px(1.5))
                            .inset()
                    };
                    let glints = [glint(1., 0.45), glint(-0.75, 0.2)];
                    window.paint_inset_shadows(bounds, radius.into(), &glints);
                }
                if let Some(color) = bar {
                    let bar = Bounds::new(bounds.origin, size(px(4.), bounds.size.height));
                    window.paint_quad(fill(bar, color));
                }
                if moving {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// 桁ごとに回って変わる数字。横に付く単位は、回っている間も動かない。
pub fn figure(
    id: impl Into<SharedString>,
    parts: impl IntoIterator<Item = (i64, &'static str)>,
    text_size: f32,
    cx: &App,
) -> Div {
    let id = id.into();
    let line = (text_size * 1.3).round();
    let unit_color = theme(cx).text_secondary;
    h_flex()
        .items_end()
        .flex_shrink_0()
        .whitespace_nowrap()
        .children(parts.into_iter().enumerate().map(|(ix, (value, unit))| {
            h_flex()
                .items_end()
                .when(ix > 0, |this| this.ml_1())
                .child(rolling(format!("{id}-{ix}"), value, text_size, line, cx))
                .child(
                    div()
                        .text_size(px((text_size * 0.55).max(12.)))
                        .line_height(px(line * 0.8))
                        .ml(px(2.))
                        .text_color(unit_color)
                        .child(unit),
                )
        }))
}

fn rolling(
    id: String,
    value: i64,
    text_size: f32,
    line: f32,
    cx: &App,
) -> impl IntoElement + use<> {
    let text = with_separators(value);
    let places = text.len();
    let scans = theme(cx).scans();
    let name = id.clone();
    h_flex()
        .id(SharedString::from(id))
        .font(theme(cx).display.clone())
        .text_size(px(text_size))
        .line_height(px(line))
        .font_weight(FontWeight::BOLD)
        .children(text.chars().enumerate().map(|(ix, character)| {
            let Some(digit) = character.to_digit(10) else {
                return div().child(character.to_string()).into_any_element();
            };
            // 桁が増えても同じ位の数字が回り続けるように、右から数える。
            let place = places - ix;
            if scans {
                return decoded(format!("{name}-{place}-{digit}"), digit, place)
                    .h(px(line))
                    .into_any_element();
            }
            let strip = div()
                .absolute()
                .left_0()
                // 数字の幅が揃っていないフォントでも、片寄って見えないようにする。
                .w_full()
                .text_center()
                .children((0..10).map(|digit| div().h(px(line)).child(digit.to_string())))
                .with_spring(
                    ("digit", place),
                    SpringAnimation::new(ROLL)
                        .with_epsilon(0.01)
                        .to(digit as f32)
                        .from(0.),
                    move |this, digit| this.top(px(-digit * line)),
                );
            div()
                .relative()
                .h(px(line))
                .overflow_hidden()
                // 幅を決めるためだけの文字。
                .child(div().opacity(0.).child("0"))
                .child(strip)
                .into_any_element()
        }))
}

/// 桁を次々に切り替えてから、`digit` で止まる数字。上の桁ほど先に決まる。
fn decoded(id: String, digit: u32, place: usize) -> Div {
    let steps = 5 + place.min(5) as u32;
    let length = Duration::from_millis(u64::from(steps) * 45);
    div()
        .relative()
        // 幅を決めるためだけの文字。
        .child(div().opacity(0.).child("0"))
        .child(div().absolute().inset_0().text_center().with_animation(
            SharedString::from(id),
            Animation::new(length),
            {
                move |this, t| {
                    let left = ((1. - t) * steps as f32).ceil() as u32;
                    this.child(((digit + left * 3) % 10).to_string())
                }
            },
        ))
}

fn with_separators(value: i64) -> String {
    let digits = value.to_string();
    let mut text = String::new();
    for (ix, digit) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped_by_three_digits() {
        for (value, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (1234567, "1,234,567"),
        ] {
            assert_eq!(with_separators(value), text);
        }
    }

    #[test]
    fn gliding_starts_where_it_is_and_ends_at_the_target() {
        let start = Instant::now();
        let mut gliding = Gliding {
            edges: [SpringState::default(); 4],
            target: [0.; 4],
            updated_at: start,
            area: Size::default(),
        };
        // 長く止まっていても、動き始めで飛ばない。
        let after = |ms| start + Duration::from_millis(ms);
        let (edges, moving) = gliding.advance([100., 0., 0., 0.], GLIDE, after(10_000), false);
        assert_eq!((edges[0], moving), (0., true));
        let (edges, _) = gliding.advance([100., 0., 0., 0.], GLIDE, after(10_050), false);
        assert!((1. ..100.).contains(&edges[0]));
        let (edges, moving) = gliding.advance([100., 0., 0., 0.], GLIDE, after(11_000), false);
        assert_eq!((edges[0], moving), (100., false));
        let (edges, moving) = gliding.advance([0., 0., 0., 0.], GLIDE, after(11_010), true);
        assert_eq!((edges[0], moving), (0., false));
    }
}
