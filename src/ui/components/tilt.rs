//! マウスを乗せたカバーを、手前の縁が浮き上がるように傾ける。
//!
//! GPUIは画像を長方形にしか描けないので、傾けた絵をここで作って渡す。元の画素の間を補って
//! 読み、縁は透け具合で表すので、斜めの辺もぎざぎざにならない。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ImageId, ImgResourceLoader, IntoElement,
    ParentElement as _, Pixels, Point, RenderImage, RenderOnce, Resource, SpringConfig,
    SpringState, Styled as _, Window, black, canvas, div, point, prelude::FluentBuilder as _, px,
    size,
};
use image::imageops::{FilterType, crop_imm, resize};
use image::{Frame, RgbaImage};

use crate::ui::components::motion::glide_spring;
use crate::ui::theme::{Shade, theme};

/// 目からカバーまでの距離。近いほど、手前と奥の大きさの差が開く。
const DISTANCE: f32 = 900.;
/// 傾きの角度（ラジアン）。下の縁がいつも手前に来て、マウスに合わせて少し変わる。
const LEAN: f32 = 0.17;
const LEAN_SWAY: f32 = 0.08;
const TURN_SWAY: f32 = 0.14;
/// 手前と上へ動く量。
const LIFT: f32 = 44.;
const RISE: f32 = 13.;

/// マウスが乗っている間だけ傾くカバー。`flat` は、乗っていないときに見せるもの。
#[derive(IntoElement)]
pub struct Tilt {
    pub id: i64,
    pub path: Option<PathBuf>,
    pub radius: f32,
    /// カバーの中でのマウスの位置。左上が0、右下が1。
    pub pointer: Option<Point<f32>>,
    pub flat: AnyElement,
}

/// 傾き具合。`amount` が0なら、元の絵と同じになる。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    amount: f32,
    pointer: Point<f32>,
}

struct State {
    amount: SpringState,
    pointer: [SpringState; 2],
    updated_at: Instant,
    /// 使っている画像と大きさに合わせて用意した絵。
    texture: Option<(ImageId, [usize; 2], Texture)>,
    /// 最後に作った絵と、置く場所のずれ。
    shown: Option<(Pose, Arc<RenderImage>, Point<f32>)>,
    /// 傾けた絵を出しているので、平らなカバーは描かなくてよい。
    covers: bool,
}

impl State {
    fn advance(&mut self, target: Option<Point<f32>>, spring: SpringConfig, still: bool) -> Pose {
        let now = Instant::now();
        let elapsed = now.duration_since(self.updated_at).as_secs_f32();
        self.updated_at = now;
        let rest = |position| SpringState {
            position,
            velocity: 0.,
        };
        let step = |state: &mut SpringState, target: f32| {
            *state = spring.step(*state, target, elapsed);
            if still || spring.is_settled(*state, target, 0.002) {
                *state = rest(target);
            }
        };
        if let Some(target) = target {
            let target = [target.x, target.y];
            for (state, target) in self.pointer.iter_mut().zip(target) {
                match self.amount.position == 0. {
                    true => *state = rest(target),
                    false => step(state, target),
                }
            }
        }
        step(&mut self.amount, if target.is_some() { 1. } else { 0. });
        Pose {
            amount: self.amount.position.max(0.),
            pointer: point(self.pointer[0].position, self.pointer[1].position),
        }
    }

    fn is_moving(&self, target: Option<Point<f32>>) -> bool {
        let goal = if target.is_some() { 1. } else { 0. };
        let off = |target: Point<f32>| {
            self.pointer[0].position != target.x || self.pointer[1].position != target.y
        };
        self.amount.position != goal || target.is_some_and(off)
    }

    fn clear(&mut self, window: Option<&mut Window>, cx: &mut App) {
        self.texture = None;
        self.covers = false;
        if let Some((_, image, _)) = self.shown.take() {
            cx.drop_image(image, window);
        }
    }
}

impl RenderOnce for Tilt {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(("tilt", self.id as u64), cx, |_, cx| {
            cx.on_release(|state: &mut State, cx| state.clear(None, cx))
                .detach();
            State {
                amount: SpringState::default(),
                pointer: [SpringState::default(); 2],
                updated_at: Instant::now(),
                texture: None,
                shown: None,
                covers: false,
            }
        });
        let covered = state.read(cx).covers;
        let (spring, shade) = (glide_spring(cx), theme(cx).shade());
        let Tilt {
            path,
            radius,
            pointer,
            flat,
            ..
        } = self;
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let still = cx.reduce_motion();
            state.update(cx, |state, cx| {
                let pose = state.advance(pointer, spring, still);
                if state.is_moving(pointer) {
                    window.request_animation_frame();
                }
                let resting = pose.amount == 0. && pointer.is_none();
                if resting && !covered {
                    window.paint_drop_shadows(area, px(radius).into(), &shadows(shade, 0., false));
                    return state.clear(Some(window), cx);
                }
                let picture = path.as_ref().and_then(|path| {
                    let source = Resource::Path(path.as_path().into());
                    window.use_asset::<ImgResourceLoader>(&source, cx)?.ok()
                });
                state.covers = picture.is_some() && !resting;
                let tilted = picture.is_some();
                let shadows = shadows(shade, pose.amount.min(1.), tilted);
                window.paint_drop_shadows(area, px(radius).into(), &shadows);
                let Some(picture) = picture else {
                    return;
                };
                if resting {
                    // 平らなカバーは、次の描画から戻る。
                    window.request_animation_frame();
                }
                state.paint(&picture, pose, area, radius, window, cx);
            });
        };
        div()
            .relative()
            .size_full()
            .child(canvas(|_, _, _| {}, paint).absolute().inset_0())
            .when(!covered, |this| this.child(flat))
    }
}

impl State {
    fn paint(
        &mut self,
        picture: &RenderImage,
        pose: Pose,
        area: Bounds<Pixels>,
        radius: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let device = |length: Pixels| (length.as_f32() * scale).round();
        let (width, height) = (device(area.size.width), device(area.size.height));
        let shape = [width as usize, height as usize];
        if self
            .texture
            .as_ref()
            .is_none_or(|(id, known, _)| (*id, *known) != (picture.id, shape))
        {
            self.texture = Texture::new(picture, shape, radius * scale)
                .map(|texture| (picture.id, shape, texture));
            if let Some((_, image, _)) = self.shown.take() {
                cx.drop_image(image, Some(window));
            }
        }
        let Some((_, _, texture)) = &self.texture else {
            self.covers = false;
            return;
        };
        if self.shown.as_ref().is_none_or(|(known, ..)| *known != pose) {
            let (pixels, offset) = texture.tilt(pose, scale);
            let image = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
            let old = self.shown.replace((pose, image, offset));
            if let Some((_, old, _)) = old {
                cx.drop_image(old, Some(window));
            }
        }
        if let Some((_, image, offset)) = &self.shown {
            let extent = image.size(0);
            let origin = point(
                px((device(area.left()) + offset.x) / scale),
                px((device(area.top()) + offset.y) / scale),
            );
            let bounds = Bounds::new(
                origin,
                size(
                    px(i32::from(extent.width) as f32 / scale),
                    px(i32::from(extent.height) as f32 / scale),
                ),
            );
            // 失敗するのは描画の仕組みが画像を受け取れないときだけで、影だけが残る。
            let _ = window.paint_image(bounds, bounds, px(0.).into(), image.clone(), 0, false);
        }
    }
}

/// 浮くほど、影が下へ離れて濃くなる。傾けた絵は奥の縁が狭くなるので、縁に沿う影は消していく。
fn shadows(shade: Shade, amount: f32, tilted: bool) -> Vec<BoxShadow> {
    let mut layers = shade.at(14.);
    if tilted {
        for layer in &mut layers {
            layer.color.a *= 1. - amount;
        }
    }
    let strength = if shade.dark { 0.8 } else { 0.5 } * shade.strength;
    layers.push(
        BoxShadow::new(px(0.), px(26.), black().opacity(strength * amount))
            .blur_radius(px(30.))
            .spread_radius(px(-12.)),
    );
    layers
}

/// 画素ごとの色。透け具合を掛けてあるので、そのまま足し合わせて混ぜられる。
type Color = [f32; 4];

/// カバーと同じ大きさに縮めて角を丸めた絵。周りに、透明な画素を1つずつ付ける。
struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<Color>,
}

impl Texture {
    fn new(picture: &RenderImage, [width, height]: [usize; 2], radius: f32) -> Option<Texture> {
        let extent = picture.size(0);
        let source = RgbaImage::from_raw(
            u32::try_from(i32::from(extent.width)).ok()?,
            u32::try_from(i32::from(extent.height)).ok()?,
            picture.as_bytes(0)?.to_vec(),
        )?;
        Texture::from_image(&source, [width, height], radius)
    }

    fn from_image(source: &RgbaImage, [width, height]: [usize; 2], radius: f32) -> Option<Texture> {
        let (w, h) = (source.width() as f32, source.height() as f32);
        if width == 0 || height == 0 || w == 0. || h == 0. {
            return None;
        }
        // 平らなカバーと同じく、はみ出す分を切り取る。
        let ratio = (w / width as f32).min(h / height as f32);
        let (crop_w, crop_h) = (width as f32 * ratio, height as f32 * ratio);
        let crop = crop_imm(
            source,
            ((w - crop_w) / 2.).round() as u32,
            ((h - crop_h) / 2.).round() as u32,
            (crop_w.round() as u32).max(1),
            (crop_h.round() as u32).max(1),
        );
        let small = resize(&*crop, width as u32, height as u32, FilterType::Triangle);
        let mut pixels = vec![[0.; 4]; (width + 2) * (height + 2)];
        let half = (width as f32 / 2., height as f32 / 2.);
        for (x, y, pixel) in small.enumerate_pixels() {
            // 角の丸みの縁までの距離から、画素がどれだけ隠れるかを求める。
            let from_corner = |at: u32, half: f32| (at as f32 + 0.5 - half).abs() - (half - radius);
            let (dx, dy) = (from_corner(x, half.0), from_corner(y, half.1));
            let outside = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius;
            let alpha = f32::from(pixel[3]) / 255. * (0.5 - outside).clamp(0., 1.);
            let color = [0, 1, 2].map(|ix| f32::from(pixel[ix]) * alpha);
            pixels[(y as usize + 1) * (width + 2) + x as usize + 1] =
                [color[0], color[1], color[2], alpha];
        }
        Some(Texture {
            width,
            height,
            pixels,
        })
    }

    /// 左上の画素の中心を0とした位置の色を、周りの4つから求める。
    fn sample(&self, x: f32, y: f32) -> Color {
        let (x, y) = (x + 1., y + 1.);
        if !(x >= 0. && y >= 0. && x < self.width as f32 + 1. && y < self.height as f32 + 1.) {
            return [0.; 4];
        }
        let (left, top) = (x as usize, y as usize);
        let (fx, fy) = (x - left as f32, y - top as f32);
        let row = self.width + 2;
        let at = top * row + left;
        let near = [
            (self.pixels[at], (1. - fx) * (1. - fy)),
            (self.pixels[at + 1], fx * (1. - fy)),
            (self.pixels[at + row], (1. - fx) * fy),
            (self.pixels[at + row + 1], fx * fy),
        ];
        let mut color = [0.; 4];
        for (pixel, weight) in near {
            for ix in 0..4 {
                color[ix] += pixel[ix] * weight;
            }
        }
        color
    }

    /// 傾けた絵と、元の左上から見た、絵の左上の位置。
    fn tilt(&self, pose: Pose, scale: f32) -> (RgbaImage, Point<f32>) {
        let (width, height) = (self.width as f32, self.height as f32);
        let view = View::new(pose, scale);
        let corners = [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)]
            .map(|(x, y)| view.project(x * width / 2., y * height / 2.));
        let edge = |pick: fn(&(f32, f32)) -> f32, half: f32| {
            let values = corners.iter().map(|corner| pick(corner) + half);
            let low = values.clone().fold(f32::MAX, f32::min);
            let high = values.fold(f32::MIN, f32::max);
            (low.floor() - 1., high.ceil() + 1.)
        };
        let (left, right) = edge(|corner| corner.0, width / 2.);
        let (top, bottom) = edge(|corner| corner.1, height / 2.);
        let light = Light::new(pose, width, height);
        let mut picture = RgbaImage::new((right - left) as u32, (bottom - top) as u32);
        for (column, line, pixel) in picture.enumerate_pixels_mut() {
            let x = left + column as f32 + 0.5 - width / 2.;
            let y = top + line as f32 + 0.5 - height / 2.;
            let (x, y) = view.unproject(x, y);
            let [r, g, b, alpha] = self.sample(x + width / 2. - 0.5, y + height / 2. - 0.5);
            if alpha <= 0. {
                continue;
            }
            let shine = light.at(x, y);
            let value = |color: f32| ((color / alpha) * (1. - shine) + 255. * shine).round() as u8;
            pixel.0 = [value(r), value(g), value(b), (alpha * 255.).round() as u8];
        }
        (picture, point(left, top))
    }
}

/// 傾けたカバーの上の点と、画面の点の対応。どちらもカバーの中央が原点。
struct View {
    forward: [[f32; 3]; 3],
    back: [[f32; 3]; 3],
    rise: f32,
}

impl View {
    fn new(Pose { amount, pointer }: Pose, scale: f32) -> View {
        let lean = (LEAN + (pointer.y - 0.5) * 2. * LEAN_SWAY) * amount;
        let turn = (pointer.x - 0.5) * 2. * TURN_SWAY * amount;
        let ((lean_sin, lean_cos), (turn_sin, turn_cos)) = (lean.sin_cos(), turn.sin_cos());
        let distance = DISTANCE * scale;
        // 横に回してから縦に倒す。下と、マウスのある側が手前に来る。
        let forward = [
            [distance * turn_cos, 0., 0.],
            [-distance * lean_sin * turn_sin, distance * lean_cos, 0.],
            [
                -lean_cos * turn_sin,
                -lean_sin,
                distance - LIFT * scale * amount,
            ],
        ];
        View {
            forward,
            back: inverse(forward),
            rise: RISE * scale * amount,
        }
    }

    fn project(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = apply(&self.forward, x, y);
        (x, y - self.rise)
    }

    fn unproject(&self, x: f32, y: f32) -> (f32, f32) {
        apply(&self.back, x, y + self.rise)
    }
}

fn apply(matrix: &[[f32; 3]; 3], x: f32, y: f32) -> (f32, f32) {
    let [a, b, c] = matrix.map(|row| row[0] * x + row[1] * y + row[2]);
    (a / c, b / c)
}

/// 大きさは割り算で消えるので、行列式では割らない。
fn inverse(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let minor =
        |r0: usize, r1: usize, c0: usize, c1: usize| m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0];
    [
        [minor(1, 2, 1, 2), -minor(0, 2, 1, 2), minor(0, 1, 1, 2)],
        [-minor(1, 2, 0, 2), minor(0, 2, 0, 2), -minor(0, 1, 0, 2)],
        [minor(1, 2, 0, 1), -minor(0, 2, 0, 1), minor(0, 1, 0, 1)],
    ]
}

/// 左上からの光。マウスに合わせて動く斜めの境目が、ガラスの映り込みに見える。
struct Light {
    amount: f32,
    /// 斜めの向きに進んだ割合。左上の角が0、右下の角が1。
    across: [f32; 2],
    edge: f32,
}

impl Light {
    fn new(Pose { amount, pointer }: Pose, width: f32, height: f32) -> Light {
        const X: f32 = 0.82;
        const Y: f32 = 0.57;
        let length = width * X + height * Y;
        Light {
            amount: amount.min(1.),
            across: [X / length, Y / length],
            edge: 0.24 + 0.42 * (pointer.x * 0.6 + pointer.y * 0.4),
        }
    }

    /// 白を混ぜる割合。
    fn at(&self, x: f32, y: f32) -> f32 {
        let across = 0.5 + x * self.across[0] + y * self.across[1];
        let glow = 0.2 * (1. - across / (self.edge + 0.25)).clamp(0., 1.);
        let glass = 0.11 * ((self.edge - across) / 0.008 + 0.5).clamp(0., 1.);
        (1. - (1. - glow) * (1. - glass)) * self.amount
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(radius: f32) -> Texture {
        let gray = RgbaImage::from_fn(400, 600, |x, y| {
            image::Rgba([(x / 2) as u8, (y / 3) as u8, 90, 255])
        });
        Texture::from_image(&gray, [200, 300], radius).unwrap()
    }

    fn pose(amount: f32, x: f32, y: f32) -> Pose {
        Pose {
            amount,
            pointer: point(x, y),
        }
    }

    #[test]
    fn an_untilted_cover_is_the_same_picture() {
        let (picture, offset) = texture(0.).tilt(pose(0., 0.5, 0.5), 1.);
        assert_eq!((offset.x, offset.y), (-1., -1.));
        for (x, y) in [(0, 0), (120, 40), (199, 299)] {
            let pixel = picture.get_pixel(x + 1, y + 1);
            assert!(pixel[0].abs_diff(x as u8) <= 1, "{x},{y}: {pixel:?}");
            assert!(
                pixel[1].abs_diff((y * 2 / 3) as u8) <= 1,
                "{x},{y}: {pixel:?}"
            );
            assert_eq!(pixel[3], 255);
        }
        assert_eq!(picture.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn views_can_be_undone_and_the_near_edge_is_wider() {
        for (x, y) in [(0., 0.), (0.5, 0.5), (1., 0.2)] {
            let view = View::new(pose(1., x, y), 1.25);
            let (px, py) = view.project(70., -120.);
            let (bx, by) = view.unproject(px, py);
            assert!((bx - 70.).abs() < 0.01 && (by + 120.).abs() < 0.01);
            let width = |y: f32| view.project(100., y).0 - view.project(-100., y).0;
            assert!(width(150.) > width(-150.) + 5.);
        }
    }

    /// 縁がぎざぎざなら、行ごとの幅は1画素ずつ飛んで変わる。
    #[test]
    fn slanted_edges_are_smooth() {
        let (picture, _) = texture(0.).tilt(pose(1., 0.9, 0.5), 1.);
        let widths: Vec<f32> = picture
            .rows()
            .map(|row| row.map(|pixel| f32::from(pixel[3]) / 255.).sum())
            .collect();
        let middle = &widths[30..widths.len() - 30];
        let slope = (middle[middle.len() - 1] - middle[0]) / (middle.len() - 1) as f32;
        assert!(slope > 0.02, "手前ほど広い: {slope}");
        for (ix, width) in middle.iter().enumerate() {
            let straight = middle[0] + slope * ix as f32;
            assert!(
                (width - straight).abs() < 0.6,
                "{ix}行目: {width} {straight}"
            );
        }
    }
}
