//! 光を曲げるガラス。`trim = "glass"` のスタイルで使う。
//!
//! GPUIは、後ろに描いたものをぼかせない。代わりに、自分で作った壁紙を、くっきりしたものと
//! ぼかしたものの2枚用意し、ガラスの面には、ぼかしたほうをウィンドウに位置を合わせて貼る。
//! ガラスの上にガラスは重ねない。中に置く部品は、薄い白で塗るだけにする。

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnimationExt as _, AnyElement, App, Asset, Background, Bounds, BoxShadow, ContentMask,
    ElementId, HitboxBehavior, IntoElement, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Pixels, Point, RenderImage, RenderOnce, Styled as _, Window, black, canvas,
    div, fill, linear_color_stop, linear_gradient, point, px, size, white,
};
use image::{Frame, Rgba, RgbaImage};

use super::motion::entrance;
use crate::ui::theme::theme;

/// 壁紙の画素の数。なだらかな絵なので、ウィンドウの大きさに引き伸ばしても粗さは見えない。
const WIDTH: usize = 1280;
const HEIGHT: usize = 800;
/// すりガラスのぼけ具合。
const BLUR: usize = 26;
/// 壁紙の明るさの上限（WCAGの相対輝度）。どこに置いても、上の文字が読める。
const BRIGHTEST: f32 = 0.07;

type Color = [f32; 3];

/// 幕が垂れるような、光の波。
struct Wave {
    /// 上端の高さと、2つのうねりの（高さ、回数、ずれ）。画面の高さと幅を1とする。
    top: f32,
    swells: [(f32, f32, f32); 2],
    /// 上端の明るさが、下へ消えていく長さ。
    fall: f32,
    color: u32,
}

const WAVES: [Wave; 6] = [
    Wave {
        top: 0.16,
        swells: [(0.13, 0.55, 0.62), (0.03, 1.7, 0.1)],
        fall: 0.34,
        color: 0x3a56e8,
    },
    Wave {
        top: 0.34,
        swells: [(0.17, 0.62, 0.18), (0.035, 1.4, 0.5)],
        fall: 0.3,
        color: 0x7a3df0,
    },
    Wave {
        top: 0.5,
        swells: [(0.15, 0.7, 0.8), (0.04, 1.9, 0.3)],
        fall: 0.26,
        color: 0xd6409a,
    },
    Wave {
        top: 0.62,
        swells: [(0.13, 0.66, 0.32), (0.03, 1.5, 0.9)],
        fall: 0.3,
        color: 0x2f6bff,
    },
    Wave {
        top: 0.79,
        swells: [(0.1, 0.8, 0.95), (0.025, 2.1, 0.2)],
        fall: 0.24,
        color: 0x12a5b8,
    },
    Wave {
        top: 0.95,
        swells: [(0.09, 0.74, 0.45), (0.02, 1.8, 0.7)],
        fall: 0.3,
        color: 0x5a48e6,
    },
];

fn channels(hex: u32) -> Color {
    [16, 8, 0].map(|shift| ((hex >> shift) & 0xff) as f32 / 255.)
}

fn mix(from: Color, to: Color, share: f32) -> Color {
    std::array::from_fn(|ix| from[ix] + (to[ix] - from[ix]) * share)
}

fn luminance(color: Color) -> f32 {
    let [r, g, b] = color.map(|value| match value {
        value if value <= 0.04045 => value / 12.92,
        value => ((value + 0.055) / 1.055).powf(2.4),
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// 明るすぎる色を、色合いを保って暗くする。
fn dimmed(color: Color) -> Color {
    let excess = luminance(color) / BRIGHTEST;
    match excess > 1. {
        true => color.map(|value| value * excess.powf(-1. / 2.3)),
        false => color,
    }
}

/// くっきりした壁紙。
fn waves(width: usize, height: usize) -> Vec<Color> {
    let (night, dusk, sea) = (channels(0x0b1138), channels(0x2a0f45), channels(0x062a45));
    let turn = std::f32::consts::TAU;
    // 波の高さは横の位置だけで決まるので、列ごとに1回だけ求める。
    let tops: Vec<[f32; WAVES.len()]> = (0..width)
        .map(|x| {
            let u = x as f32 / width as f32;
            std::array::from_fn(|ix| {
                let Wave { top, swells, .. } = &WAVES[ix];
                let swell = |&(high, count, shift): &(f32, f32, f32)| {
                    high * ((u * count + shift) * turn).sin()
                };
                top + swells.iter().map(swell).sum::<f32>()
            })
        })
        .collect();
    let colors = WAVES.map(|wave| channels(wave.color));
    let sharp = 1.4 / height as f32;
    let pixel = |ix: usize| {
        let (x, y) = (ix % width, ix / width);
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        let mut color = mix(mix(night, dusk, u), sea, v * (1. - u));
        for ((wave, &top), &tone) in WAVES.iter().zip(&tops[x]).zip(&colors) {
            let deep = v - top;
            if deep < -sharp {
                continue;
            }
            let edge = ((deep + sharp) / (sharp * 2.)).clamp(0., 1.);
            let fade = (-deep.max(0.) / wave.fall * 2.4).exp();
            // 下へいくほど暗く沈み、次の波との間に奥行きが出る。
            let body = mix(night, tone, 0.12 + 0.88 * fade);
            color = mix(color, body, edge * (0.5 + 0.5 * fade));
            let shine = (-deep.max(0.) * height as f32 / 5.).exp() * edge;
            color = mix(color, [1.; 3], shine * 0.2);
        }
        dimmed(color)
    };
    (0..width * height).map(pixel).collect()
}

/// 縦と横に3回ずつ均して、ガウスぼかしに近づける。
fn blurred(mut pixels: Vec<Color>, width: usize, height: usize, reach: usize) -> Vec<Color> {
    let mut line = Vec::new();
    let mut smooth = |count: usize, at: &dyn Fn(usize) -> usize, pixels: &mut Vec<Color>| {
        for _ in 0..3 {
            line.clear();
            line.extend((0..count).map(|ix| pixels[at(ix)]));
            let near = |ix: isize| line[ix.clamp(0, count as isize - 1) as usize];
            let reach = reach as isize;
            let mut sum = [0.; 3];
            for ix in -reach..=reach {
                sum = std::array::from_fn(|c| sum[c] + near(ix)[c]);
            }
            for ix in 0..count {
                pixels[at(ix)] = sum.map(|value| value / (reach * 2 + 1) as f32);
                let (next, last) = (near(ix as isize + reach + 1), near(ix as isize - reach));
                sum = std::array::from_fn(|c| sum[c] + next[c] - last[c]);
            }
        }
    };
    for y in 0..height {
        smooth(width, &|x| y * width + x, &mut pixels);
    }
    for x in 0..width {
        smooth(height, &|y| y * width + x, &mut pixels);
    }
    pixels
}

/// ガラスの後ろに見える壁紙。ぼけると色が鈍るので、鮮やかさを戻す。
fn frosted(pixels: Vec<Color>, width: usize, height: usize, reach: usize) -> Vec<Color> {
    let vivid = |color: Color| {
        let gray = (color[0] + color[1] + color[2]) / 3.;
        dimmed(color.map(|value| (gray + (value - gray) * 1.35).clamp(0., 1.)))
    };
    let pixels = blurred(pixels, width, height, reach);
    pixels.into_iter().map(vivid).collect()
}

/// 色の段が縞に見えないように、画素ごとにわずかな差を付ける。
fn picture(pixels: &[Color]) -> RgbaImage {
    RgbaImage::from_fn(WIDTH as u32, HEIGHT as u32, |x, y| {
        let mixed = (x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77))
            .wrapping_mul(0x2c1b_3c6d)
            .rotate_left(13)
            .wrapping_mul(0xc2b2_ae3d);
        let grain = (mixed >> 8) as f32 / (1 << 24) as f32;
        let [r, g, b] = pixels[y as usize * WIDTH + x as usize]
            .map(|value| (value * 255. + grain).clamp(0., 255.) as u8);
        // GPUIは、青、緑、赤の順に受け取る。
        Rgba([b, g, r, 255])
    })
}

struct Wallpaper;

impl Asset for Wallpaper {
    /// ぼかしたものか。
    type Source = bool;
    type Output = Arc<RenderImage>;

    #[allow(clippy::manual_async_fn)]
    fn load(soft: bool, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let pixels = waves(WIDTH, HEIGHT);
            let pixels = match soft {
                true => frosted(pixels, WIDTH, HEIGHT, BLUR),
                false => pixels,
            };
            Arc::new(RenderImage::new(vec![Frame::new(picture(&pixels))]))
        }
    }
}

/// 中心から広がる白い光。画像には透け具合を渡せないので、強さごとに作る。
struct Glow;

const GLOW: u32 = 192;
const GLOW_LEVELS: f32 = 24.;

impl Asset for Glow {
    type Source = u8;
    type Output = Arc<RenderImage>;

    #[allow(clippy::manual_async_fn)]
    fn load(level: u8, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let strength = f32::from(level) / GLOW_LEVELS * 255.;
            let half = GLOW as f32 / 2.;
            let picture = RgbaImage::from_fn(GLOW, GLOW, |x, y| {
                let far = (x as f32 + 0.5 - half).hypot(y as f32 + 0.5 - half) / half;
                let near = (1. - far).max(0.);
                Rgba([255, 255, 255, (near * near * strength) as u8])
            });
            Arc::new(RenderImage::new(vec![Frame::new(picture)]))
        }
    }
}

/// 角の丸い `area` の中に、`at` から広がる光を描く。
fn paint_glow(
    area: Bounds<Pixels>,
    radius: f32,
    at: Point<Pixels>,
    reach: f32,
    strength: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let level = (strength.clamp(0., 1.) * GLOW_LEVELS).round() as u8;
    if level == 0 {
        return;
    }
    if let Some(glow) = window.use_asset::<Glow>(&level, cx) {
        let light = Bounds::centered_at(at, size(px(reach * 2.), px(reach * 2.)));
        let _ = window.paint_image(area, light, px(radius).into(), glow, 0, false);
    }
}

/// ウィンドウに位置を合わせた、くっきりした壁紙。
fn paint_wallpaper(area: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let whole = Bounds::new(Point::default(), window.viewport_size());
    match window.use_asset::<Wallpaper>(&false, cx) {
        Some(picture) => window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            // 失敗するのは描画の仕組みが画像を受け取れないときだけで、地の色が残る。
            let _ = window.paint_image(whole, whole, px(0.).into(), picture, 0, false);
        }),
        None => window.paint_quad(fill(area, theme(cx).page)),
    }
}

/// ガラスの厚みと濃さ。
#[derive(Clone, Copy)]
pub struct Pane {
    /// 光が曲がる、縁の幅。
    bezel: f32,
    /// 上の文字のために重ねる、暗さと明るさ。
    dim: f32,
    light: f32,
}

impl Pane {
    /// 高く浮くものほど厚い。厚いガラスは強く光を曲げ、後ろを隠す。
    pub fn at(elevation: f32) -> Pane {
        Pane {
            bezel: (7. + elevation * 0.4).min(22.),
            dim: (elevation * 0.012).clamp(0.12, 0.38),
            light: 0.1,
        }
    }

    /// 奥まった、暗いガラス。
    pub fn sunken() -> Pane {
        Pane {
            bezel: 16.,
            dim: 0.42,
            light: 0.02,
        }
    }

    pub fn scaled(self, scale: f32) -> Pane {
        Pane {
            bezel: self.bezel * scale,
            ..self
        }
    }

    pub fn paint(self, area: Bounds<Pixels>, radius: f32, window: &mut Window, cx: &mut App) {
        let (width, height) = (area.size.width.as_f32(), area.size.height.as_f32());
        let short = width.min(height) / 2.;
        if short <= 1. {
            return;
        }
        let radius = radius.min(short);
        let whole = Bounds::new(Point::default(), window.viewport_size());
        let frost = window.use_asset::<Wallpaper>(&true, cx);
        let flat = theme(cx).card;
        // `bend` だけ内側を、縁に引き寄せて見せる。
        let sheet = |inset: f32, bend: f32, window: &mut Window| {
            let part = area.dilate(px(-inset));
            let radius = px((radius - inset).max(0.));
            let Some(frost) = frost.clone() else {
                return window.paint_quad(fill(part, flat).corner_radii(radius));
            };
            let stretch = |half: f32| half / (half - bend.min(half * 0.6));
            let (sx, sy) = (stretch(width / 2.), stretch(height / 2.));
            let center = area.center();
            let image = Bounds::new(
                point(
                    center.x + (whole.left() - center.x) * sx,
                    center.y + (whole.top() - center.y) * sy,
                ),
                size(whole.size.width * sx, whole.size.height * sy),
            );
            let _ = window.paint_image(part, image, radius.into(), frost, 0, false);
        };
        let bezel = self.bezel.min(short * 0.6);
        // 縁の丸みは、外側ほど急に落ちる。ガラスの中へ入った光は、傾いた所ほど強く曲がる。
        let bend = |inset: f32| {
            let slope = (1. - inset / bezel).clamp(0., 1.);
            slope * slope * bezel * 5.
        };
        sheet(0., bend(0.), window);

        // 左上からの光を受ける縁。向かいの角にも、弱く回り込む。
        let edge = fill(area, white()).corner_radii(px(radius));
        let mut lit = |light: Background| {
            let mut edge = edge.clone();
            edge.background = light;
            window.paint_quad(edge);
        };
        let fading = |angle: f32, alpha: f32, end: f32| {
            linear_gradient(
                angle,
                linear_color_stop(white().opacity(alpha), 0.),
                linear_color_stop(white().opacity(0.), end),
            )
        };
        lit(white().opacity(0.16).into());
        lit(fading(150., 0.62, 0.55));
        lit(fading(330., 0.34, 0.4));
        if !cx.reduce_motion() {
            follow(area, radius, window, cx);
        }

        const RINGS: usize = 7;
        for ring in 0..=RINGS {
            let share = ring as f32 / RINGS as f32;
            let inset = 1. + (bezel - 1.).max(0.) * share;
            sheet(inset, bend(inset), window);
        }
        let inner = area.dilate(px(-1.));
        let corner = px((radius - 1.).max(0.));
        let tint = linear_gradient(
            180.,
            linear_color_stop(white().opacity(self.light * 1.3), 0.),
            linear_color_stop(white().opacity(self.light * 0.6), 1.),
        );
        window.paint_quad(fill(inner, black().opacity(self.dim)).corner_radii(corner));
        window.paint_quad(fill(inner, tint).corner_radii(corner));
        // 厚みの内側で跳ね返る光。
        let glint = |down: f32, blur: f32, alpha: f32| {
            BoxShadow::new(px(0.), px(down), white().opacity(alpha))
                .blur_radius(px(blur))
                .inset()
        };
        let glints = [
            glint(1., 2., 0.16),
            glint(bezel * 0.2, bezel, 0.1),
            glint(-bezel * 0.15, bezel, 0.05),
        ];
        window.paint_inset_shadows(inner, corner.into(), &glints);
    }
}

/// マウスの近くの縁を明るくして、動きに合わせて描き直す。
fn follow(area: Bounds<Pixels>, radius: f32, window: &mut Window, cx: &mut App) {
    const REACH: f32 = 170.;
    let near = area.dilate(px(REACH));
    let pointer = window.mouse_position();
    let shown = near.contains(&pointer);
    if shown {
        paint_glow(area, radius, pointer, REACH, 0.85, window, cx);
    }
    let view = window.current_view();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase.bubble() && (shown || near.contains(&event.position)) {
            cx.notify(view);
        }
    });
}

/// 面の一番下に敷くガラス。面そのものは塗らず、最初の子としてこれを置く。
pub fn pane(radius: f32, pane: Pane) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, cx| pane.paint(area, radius, window, cx),
    )
    .absolute()
    .inset_0()
}

/// 壁紙そのもの。ウィンドウのどこに置いても、絵がつながる。
pub fn backdrop(cx: &App) -> Option<gpui::Div> {
    theme(cx).is_glass().then(|| {
        let paint = |area, _, window: &mut Window, cx: &mut App| paint_wallpaper(area, window, cx);
        let wallpaper = canvas(|_, _, _| {}, paint).size_full();
        div().absolute().inset_0().child(wallpaper)
    })
}

/// 上端の見出しの後ろで、中身を壁紙へ溶かす幕。`solid` までは隠し、その先の `fade` で消える。
pub fn veil(solid: f32, fade: f32, strength: f32, cx: &App) -> Option<impl IntoElement + use<>> {
    const STEPS: usize = 16;
    let step = fade / STEPS as f32;
    let shown = theme(cx).is_glass() && strength > 0.;
    shown.then(|| {
        let slice = |top: f32, height: f32, share: f32| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(top))
                .h(px(height))
                .opacity(share * strength)
                .children(backdrop(cx))
        };
        let fading = (0..STEPS).map(|ix| {
            let left = 1. - (ix as f32 + 0.5) / STEPS as f32;
            // 両端をなだらかにすると、帯の始まりと終わりが見えない。
            let share = left * left * (3. - 2. * left);
            slice(solid + ix as f32 * step, step, share)
        });
        let slices: Vec<_> = fading.collect();
        div()
            .absolute()
            .inset_0()
            .child(slice(0., solid, 1.))
            .children(slices)
    })
}

/// 現れた面を、左上から光が通り抜ける。ガラスは薄く透けて現れるのではなく、光を受けて形になる。
pub fn gleam(id: impl Into<ElementId>, radius: f32, cx: &App) -> Option<AnyElement> {
    (theme(cx).is_glass() && !cx.reduce_motion()).then(|| {
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .with_animation(id, entrance(700), move |this, t| {
                if t >= 1. {
                    return this;
                }
                let front = t * 1.5;
                this.bg(linear_gradient(
                    125.,
                    linear_color_stop(white().opacity(0.3 * (1. - t)), (front - 0.45).max(0.)),
                    linear_color_stop(white().opacity(0.), front.max(0.01)),
                ))
            })
            .into_any_element()
    })
}

/// 触れた所から光が広がる面。押す部品の、最初の子として置く。
#[derive(IntoElement)]
pub struct Touch {
    pub id: ElementId,
    pub radius: f32,
    /// 何もしていないときの、縁の光。
    pub rim: f32,
}

struct Touched {
    over: f32,
    press: f32,
    held: bool,
    at: Point<Pixels>,
    updated_at: Instant,
}

impl RenderOnce for Touch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::NamedChild(Arc::new(self.id), "touch".into());
        let state = window.use_keyed_state(id, cx, |_, _| Touched {
            over: 0.,
            press: 0.,
            held: false,
            at: Point::default(),
            updated_at: Instant::now(),
        });
        let (radius, rim) = (self.radius, self.rim);
        let still = cx.reduce_motion();
        canvas(
            |area, window, _| window.insert_hitbox(area, HitboxBehavior::Normal),
            move |area, hitbox, window, cx| {
                let short = area.size.width.min(area.size.height).as_f32() / 2.;
                let radius = radius.min(short);
                let over = hitbox.is_hovered(window);
                let pointer = window.mouse_position();
                let (glow, press, at, moving) = state.update(cx, |state, _| {
                    let now = Instant::now();
                    let elapsed = now.duration_since(state.updated_at).as_secs_f32().min(0.05);
                    state.updated_at = now;
                    if over {
                        state.at = pointer;
                    }
                    let mut moving = false;
                    let mut toward = |value: &mut f32, goal: bool, speed: f32| {
                        let goal = f32::from(u8::from(goal));
                        *value += (goal - *value) * (1. - (-elapsed * speed).exp());
                        if still || (goal - *value).abs() < 0.01 {
                            *value = goal;
                        }
                        moving |= *value != goal;
                    };
                    toward(&mut state.over, over, 14.);
                    // 押すとすぐに灯り、放すとゆっくり消える。
                    let pressed = state.held && over;
                    toward(&mut state.press, pressed, if pressed { 22. } else { 6. });
                    (state.over, state.press, state.at, moving)
                });
                let reach = area.size.width.max(area.size.height).as_f32();
                paint_glow(area, radius, at, 90. + short, glow * 0.3, window, cx);
                let spread = 40. + reach * press;
                paint_glow(area, radius, at, spread, press * 0.55, window, cx);
                let bright = rim * (1. + glow);
                if bright > 0. {
                    let glint = |down: f32, alpha: f32| {
                        BoxShadow::new(px(0.), px(down), white().opacity(alpha))
                            .blur_radius(px(1.5))
                            .inset()
                    };
                    let glints = [glint(1., bright), glint(-0.75, bright * 0.45)];
                    window.paint_inset_shadows(area, px(radius).into(), &glints);
                }
                if moving {
                    window.request_animation_frame();
                }
                let view = window.current_view();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() && (over || area.contains(&event.position)) {
                        cx.notify(view);
                    }
                });
                let (down, up) = (state.clone(), state);
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    // 部品が押下をそこで止めることがあるので、先に受け取る。
                    if phase.capture() && hitbox.is_hovered(window) {
                        down.update(cx, |state, _| state.held = true);
                        cx.notify(view);
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && up.read(cx).held {
                        up.update(cx, |state, _| state.held = false);
                        cx.notify(view);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 壁紙のいちばん明るい所に置いたガラスでも、文字が読める。
    #[test]
    fn text_on_glass_is_readable_everywhere() {
        let (width, height) = (WIDTH / 8, HEIGHT / 8);
        let page = waves(width, height);
        let back = frosted(page.clone(), width, height, BLUR / 8);
        let brightest = |pixels: &[Color]| {
            let brighter = |a: &Color, b: &Color| luminance(*a).total_cmp(&luminance(*b));
            pixels.iter().copied().max_by(brighter).unwrap()
        };
        let contrast =
            |front: Color, back: Color| (luminance(front) + 0.05) / (luminance(back) + 0.05);
        let glass = |elevation: f32| {
            let pane = Pane::at(elevation);
            let dark = brightest(&back).map(|value| value * (1. - pane.dim));
            mix(dark, [1.; 3], pane.light)
        };
        let secondary = theme_color("text_secondary");
        for (place, behind) in [
            ("ページ", brightest(&page)),
            ("ボタン", glass(12.)),
            ("カード", glass(16.)),
            ("メニュー", glass(36.)),
        ] {
            let ratio = contrast(secondary, behind);
            assert!(ratio >= 4.5, "{place}の補足: {ratio:.2}");
        }
    }

    fn theme_color(name: &str) -> Color {
        let file = include_str!("../../../assets/themes/glass.toml");
        let line = file.lines().find(|line| line.starts_with(name)).unwrap();
        let hex = line.split('#').nth(1).unwrap();
        channels(u32::from_str_radix(&hex[..6], 16).unwrap())
    }

    #[test]
    fn blurring_keeps_the_brightness() {
        let mut pixels = vec![[0.; 3]; 40 * 30];
        pixels[15 * 40 + 20] = [1.; 3];
        let soft = blurred(pixels, 40, 30, 3);
        let sum: f32 = soft.iter().map(|color| color[0]).sum();
        assert!((sum - 1.).abs() < 0.01, "{sum}");
        assert!(soft[15 * 40 + 20][0] < 0.1);
        assert!(soft[15 * 40 + 23][0] > 0.);
    }
}
