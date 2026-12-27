//! コルクの地。粒の模様を計算で作り、継ぎ目なく並べる。

use std::future::Future;
use std::sync::Arc;

use gpui::{
    App, Asset, Bounds, ContentMask, Pixels, RenderImage, Window, fill, point, px, rgb, size,
};
use image::{Frame, Rgba, RgbaImage};

use super::camera::View;
use crate::domain::Spot;

/// 模様1枚の、画素の数と、ボードの上での長さ。
const PIXELS: u32 = 768;
const LENGTH: f32 = 320.;
/// 粒の数。
const GRAINS: i32 = 62;

/// 大きい順の、模様の絵。縮めて描くとちらつくので、大きさに合うものを使う。
struct Cork;

impl Asset for Cork {
    /// 暗いテーマか。
    type Source = bool;
    type Output = [Arc<RenderImage>; 4];

    // `async fn` では、画面のスレッドの外で動かせる（`Send`）と約束できない。
    #[allow(clippy::manual_async_fn)]
    fn load(dark: bool, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let mut picture = texture(dark);
            std::array::from_fn(|_| {
                let half = halved(&picture);
                let whole = std::mem::replace(&mut picture, half);
                Arc::new(RenderImage::new(vec![Frame::new(whole)]))
            })
        }
    }
}

/// 0から1の、決まった乱数。
fn noise(x: i32, y: i32, salt: u32) -> f32 {
    let wrap = |value: i32| value.rem_euclid(GRAINS) as u32;
    let mut mixed = wrap(x)
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(wrap(y).wrapping_mul(0x85eb_ca77))
        .wrapping_add(salt.wrapping_mul(0xc2b2_ae3d));
    for shift in [15, 13, 16] {
        mixed ^= mixed >> shift;
        mixed = mixed.wrapping_mul(0x2c1b_3c6d);
    }
    (mixed >> 8) as f32 / (1 << 24) as f32
}

fn texture(dark: bool) -> RgbaImage {
    let light = if dark { 0.5 } else { 1. };
    RgbaImage::from_fn(PIXELS, PIXELS, |column, line| {
        let place = |at: u32| (at as f32 + 0.5) / PIXELS as f32;
        let (u, v) = (place(column), place(line));
        let (x, y) = (u * GRAINS as f32, v * GRAINS as f32);
        // いちばん近い粒と、2番目に近い粒。
        let (mut first, mut second, mut grain) = (f32::MAX, f32::MAX, (0, 0));
        for row in -1..=1 {
            for col in -1..=1 {
                let cell = (x.floor() as i32 + col, y.floor() as i32 + row);
                let (gx, gy) = (
                    cell.0 as f32 + noise(cell.0, cell.1, 1),
                    cell.1 as f32 + noise(cell.0, cell.1, 2),
                );
                let distance = (gx - x).hypot((gy - y) * 1.15);
                if distance < first {
                    (second, first, grain) = (first, distance, cell);
                } else if distance < second {
                    second = distance;
                }
            }
        }
        let tone = noise(grain.0, grain.1, 3);
        let base: [f32; 3] = match tone {
            tone if tone < 0.03 => [160., 114., 74.],
            tone if tone < 0.12 => [186., 142., 96.],
            tone if tone > 0.9 => [218., 179., 129.],
            _ => [205., 163., 113.],
        };
        let shade = 0.96 + 0.08 * noise(grain.0, grain.1, 4);
        // 粒と粒の間は、少し沈む。
        let edge = ((second - first) / 0.28).min(1.);
        let edge = 0.96 + 0.04 * edge * edge * (3. - 2. * edge);
        // 広い目で見たときの、ゆるやかなむら。
        let wave = |turns: f32, along: f32| (turns * std::f32::consts::TAU * along).sin();
        let broad = 1. + 0.018 * (wave(1., u) * wave(2., v) + wave(2., u + v));
        let grit = 0.985 + 0.03 * noise(column as i32 * 7, line as i32 * 5, column ^ line);
        let light = shade * edge * broad * grit * light;
        // GPUIの画像は、青が先に来る。
        let [red, green, blue] = base.map(|value| (value * light).clamp(0., 255.) as u8);
        Rgba([blue, green, red, 255])
    })
}

/// 縦横を半分にする。端の画素も自分の中だけで混ざるので、並べても継ぎ目が出ない。
fn halved(picture: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(picture.width() / 2, picture.height() / 2, |x, y| {
        let mut sum = [0_u32; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let pixel = picture.get_pixel(x * 2 + dx, y * 2 + dy);
            for (sum, &value) in sum.iter_mut().zip(&pixel.0) {
                *sum += u32::from(value);
            }
        }
        Rgba(sum.map(|sum| (sum / 4) as u8))
    })
}

/// 額縁の内側だけに描く。端は、`frame` の太さの額縁の下に隠れる。
pub fn inside_frame(
    area: Bounds<Pixels>,
    frame: f32,
    window: &mut Window,
    paint: impl FnOnce(&mut Window),
) {
    let bounds = area.dilate(px(-frame * 0.55));
    window.with_content_mask(Some(ContentMask { bounds }), paint);
}

/// 額縁の内側をコルクで埋める。模様は、貼ってあるものと一緒に動く。
/// 四角いままの角は、`frame` の太さの額縁の下に隠れる。
pub fn paint_cork(
    area: Bounds<Pixels>,
    frame: f32,
    view: View,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let inner = area.dilate(px(-frame * 0.55));
    let flat = rgb(if dark { 0x64503a } else { 0xc9a06f });
    window.paint_quad(fill(inner, flat));
    let Some(pictures) = window.use_asset::<Cork>(&dark, cx) else {
        return;
    };
    let scale = window.scale_factor();
    let length = LENGTH * view.zoom();
    // 画面での1枚の大きさより、小さくならない範囲で、いちばん小さい絵。
    let wanted = length * scale;
    let fits = |ix: &usize| (PIXELS >> ix) as f32 >= wanted * 0.9;
    let picture = &pictures[(0..pictures.len()).rev().find(fits).unwrap_or(0)];

    let first = view.to_board(area, inner.origin);
    let last = view.to_board(area, inner.bottom_right());
    let range = |from: f32, to: f32| (from / LENGTH).floor() as i32..=(to / LENGTH).floor() as i32;
    // 隣り合う絵の境目を、同じ画素にそろえる。
    let corner = |column: i32, row: i32| {
        let spot = Spot::new(column as f32 * LENGTH, row as f32 * LENGTH);
        let snap = |at: Pixels| px((at.as_f32() * scale).round() / scale);
        let at = view.to_screen(area, spot);
        point(snap(at.x), snap(at.y))
    };
    inside_frame(area, frame, window, |window| {
        for row in range(first.y, last.y) {
            for column in range(first.x, last.x) {
                let (from, to) = (corner(column, row), corner(column + 1, row + 1));
                let tile = Bounds::new(from, size(to.x - from.x, to.y - from.y));
                let _ = window.paint_image(tile, tile, px(0.).into(), picture.clone(), 0, false);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pattern_continues_across_its_edges() {
        let picture = texture(false);
        let last = PIXELS - 1;
        let differ = |a: &Rgba<u8>, b: &Rgba<u8>| u32::from(a[1].abs_diff(b[1]));
        let (mut seam, mut inside) = (0, 0);
        for ix in 0..PIXELS {
            seam += differ(picture.get_pixel(0, ix), picture.get_pixel(last, ix));
            seam += differ(picture.get_pixel(ix, 0), picture.get_pixel(ix, last));
            inside += differ(picture.get_pixel(300, ix), picture.get_pixel(301, ix));
            inside += differ(picture.get_pixel(ix, 300), picture.get_pixel(ix, 301));
        }
        assert!(seam < inside * 3 / 2, "継ぎ目 {seam}、中 {inside}");
        assert_eq!(halved(&picture).width(), PIXELS / 2);
    }
}
