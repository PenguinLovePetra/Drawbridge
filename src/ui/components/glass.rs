//! 後ろを透かして、縁で光を曲げるガラス。`trim = "glass"` のスタイルで使う。
//!
//! GPUIには、後ろに描いたものをぼかす描き方がない。描く部品（vendor/gpui_renderer_d3d11）に
//! 手を加えて、ガラスの番が来たら、そこまでに描いたものを写し取り、ぼかして、縁で曲げて描く。
//! ここでは、面ごとの厚みやぼかしの強さを決めて、その部品へ渡す。
//! ガラスの上にガラスは重ねない。中に置く部品は、薄い白で塗るだけにする。

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnimationExt as _, AnyElement, App, Asset, Bounds, BoxShadow, ContentMask, ElementId,
    HitboxBehavior, IntoElement, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Point, RenderImage, RenderOnce, Styled as _, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, point, px, size, white,
};
use gpui_renderer_d3d11::{Glass, GlassKind};
use image::{Frame, Rgba, RgbaImage};

use super::motion::entrance;
use crate::ui::theme::theme;

/// 壁紙の画素の数。なだらかな絵なので、ウィンドウの大きさに引き伸ばしても粗さは見えない。
const WIDTH: usize = 1280;
const HEIGHT: usize = 800;
/// 後ろに見えるものの明るさの上限（WCAGの相対輝度）。後ろが何でも、上の文字が読める。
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

/// 壁紙。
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
    type Source = ();
    type Output = Arc<RenderImage>;

    #[allow(clippy::manual_async_fn)]
    fn load((): (), _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            Arc::new(RenderImage::new(vec![Frame::new(picture(&waves(
                WIDTH, HEIGHT,
            )))]))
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

/// ウィンドウに位置を合わせた壁紙。
fn paint_wallpaper(area: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let whole = Bounds::new(Point::default(), window.viewport_size());
    match window.use_asset::<Wallpaper>(&(), cx) {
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
    /// 影の大きさを決める、浮いている高さ。
    elevation: f32,
    /// ぼかしの強さ（標準偏差）。
    blur: f32,
    /// 光が曲がる、縁の幅。
    bezel: f32,
    /// 後ろに見えるものの明るさの上限と、上に重ねる白の濃さ。
    brightest: f32,
    light: f32,
}

impl Pane {
    /// 高く浮くものほど厚い。厚いガラスは強く光を曲げ、後ろを強くぼかす。
    pub fn at(elevation: f32) -> Pane {
        Pane {
            elevation,
            blur: (5. + elevation * 0.35).min(24.),
            bezel: (7. + elevation * 0.4).min(22.),
            brightest: BRIGHTEST,
            light: 0.08,
        }
    }

    /// 奥まった、暗いガラス。
    pub fn sunken() -> Pane {
        Pane {
            elevation: 0.,
            blur: 14.,
            bezel: 16.,
            brightest: 0.028,
            light: 0.,
        }
    }

    pub fn scaled(self, scale: f32) -> Pane {
        Pane {
            elevation: self.elevation * scale,
            blur: self.blur * scale,
            bezel: self.bezel * scale,
            ..self
        }
    }

    /// 影の大きさだけを変える。
    pub fn shadow(self, elevation: f32) -> Pane {
        Pane { elevation, ..self }
    }

    pub fn paint(self, area: Bounds<Pixels>, radius: f32, window: &mut Window, cx: &mut App) {
        let short = area.size.width.min(area.size.height).as_f32() / 2.;
        if short <= 1. {
            return;
        }
        let pointer = match cx.reduce_motion() {
            true => None,
            false => follow(area, window),
        };
        let glass = Glass {
            kind: GlassKind::Pane,
            radius: radius.min(short),
            bezel: self.bezel.min(short * 0.6),
            // 光が届かないほど遠ければ、どこにあっても同じ。
            pointer: pointer.map_or(point(1e6, 1e6), |at| at.map(Pixels::as_f32)),
            ..self.glass()
        };
        paint(glass, area, window);
    }

    /// 面が落とす影だけを描く。
    pub fn paint_shadow(self, area: Bounds<Pixels>, radius: f32, window: &mut Window) {
        let glass = Glass {
            kind: GlassKind::Shadow,
            radius,
            ..self.glass()
        };
        paint(glass, area, window);
    }

    fn glass(self) -> Glass {
        Glass {
            blur: self.blur,
            brightest: self.brightest,
            gray: 1.,
            cover: self.light,
            rim: 1.,
            elevation: self.elevation,
            ..Glass::default()
        }
    }
}

/// 長さを画面の画素に直して、描く部品へ渡す。
fn paint(glass: Glass, area: Bounds<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let glass = Glass {
        radius: glass.radius * scale,
        blur: glass.blur * scale,
        bezel: glass.bezel * scale,
        pointer: glass.pointer.map(|length| length * scale),
        elevation: glass.elevation * scale,
        ..glass
    };
    window.paint_quad(fill(area, glass.background()));
}

/// 近くにあるマウスの、面の中心からの位置。近くの縁が明るくなるように、動くたびに描き直す。
fn follow(area: Bounds<Pixels>, window: &mut Window) -> Option<Point<Pixels>> {
    const REACH: f32 = 170.;
    let near = area.dilate(px(REACH));
    let pointer = window.mouse_position();
    let shown = near.contains(&pointer);
    let view = window.current_view();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase.bubble() && (shown || near.contains(&event.position)) {
            cx.notify(view);
        }
    });
    shown.then(|| pointer - area.center())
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
    // ウィンドウの後ろを透かすときは、そこにあるものが壁紙になる。
    let theme = theme(cx);
    (theme.is_glass() && theme.through.is_none()).then(|| {
        let paint = |area, _, window: &mut Window, cx: &mut App| paint_wallpaper(area, window, cx);
        let wallpaper = canvas(|_, _, _| {}, paint).size_full();
        div().absolute().inset_0().child(wallpaper)
    })
}

/// 上端の見出しの後ろで、くぐる中身をぼかす幕。下の端の `fade` の間に消えるので、境目は見えない。
pub fn veil(height: f32, fade: f32, strength: f32, cx: &App) -> Option<impl IntoElement + use<>> {
    (theme(cx).is_glass() && strength > 0.).then(|| {
        let veil = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let glass = Glass {
                kind: GlassKind::Veil,
                blur: 13.,
                bezel: fade,
                brightest: BRIGHTEST * 1.4,
                ..Glass::default()
            };
            paint(glass, area, window);
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(height + fade))
            .opacity(strength)
            .child(canvas(|_, _, _| {}, veil).size_full())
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
    use crate::ui::theme::style;

    /// 後ろが真っ白でも、ガラスの上の文字が読める。
    #[test]
    fn text_on_glass_is_readable_over_anything() {
        let brightest = |pixels: Vec<Color>| {
            let brighter = |a: &Color, b: &Color| luminance(*a).total_cmp(&luminance(*b));
            pixels.into_iter().max_by(brighter).unwrap()
        };
        let channel = |color: gpui::Rgba| [color.r, color.g, color.b];
        let clear_page = channel(style("glass").palette("clear", true).1.page);
        let contrast =
            |front: Color, back: Color| (luminance(front) + 0.05) / (luminance(back) + 0.05);
        // 上限に張り付いた灰色。描く部品は、どんな色もこれより暗くする。
        let glass = |pane: Pane| {
            let gray = 1.055 * pane.brightest.powf(1. / 2.4) - 0.055;
            mix([gray; 3], [1.; 3], pane.light)
        };
        // ウィンドウの後ろを透かすときは、そこに真っ白なものがあるとみなす。
        let hole = 1. - style("glass").palette("clear", true).1.through.unwrap();
        let seen_through = |kind: GlassKind, pane: Pane| {
            let glass = Glass {
                kind,
                ..pane.glass()
            };
            mix([glass.brightest_gray(hole); 3], [1.; 3], pane.light)
        };
        let page = Pane {
            light: 0.,
            ..Pane::at(0.)
        };
        for (color, place, behind) in [
            ("wave", "ページ", brightest(waves(WIDTH / 8, HEIGHT / 8))),
            ("wave", "カード", glass(Pane::at(16.))),
            ("wave", "メニュー", glass(Pane::at(36.))),
            ("wave", "ボードの地", glass(Pane::sunken())),
            ("clear", "ページ", mix(clear_page, [1.; 3], hole)),
            ("clear", "見出し", seen_through(GlassKind::Veil, page)),
            (
                "clear",
                "カード",
                seen_through(GlassKind::Pane, Pane::at(16.)),
            ),
            (
                "clear",
                "ボードの地",
                seen_through(GlassKind::Pane, Pane::sunken()),
            ),
        ] {
            let secondary = channel(style("glass").palette(color, true).1.text_secondary);
            let ratio = contrast(secondary, behind);
            assert!(ratio >= 4.5, "{color}の{place}の補足: {ratio:.2}");
        }
    }
}
