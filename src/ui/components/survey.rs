//! 測量図のような飾り。方眼、等高線、目印。`trim = "survey"` のスタイルで使う。

use std::future::Future;
use std::sync::Arc;

use gpui::{
    App, Asset, Bounds, ContentMask, Hsla, IntoElement, PathBuilder, Pixels, Point, RenderImage,
    Styled as _, Window, canvas, fill, point, px, size,
};
use image::{Frame, Rgba, RgbaImage};

use crate::ui::theme::theme;

/// 等高線の絵の、1辺の画素の数。画面の画素と1対1で並べるので、線がぼけない。
const PIXELS: usize = 1024;
/// 絵1枚の中の、高さの段の数。
const LEVELS: f32 = 13.;
/// 方眼の1マス。
const GRID: f32 = 160.;

struct Contour;

impl Asset for Contour {
    /// 暗い地に置く、明るい線か。
    type Source = bool;
    type Output = Arc<RenderImage>;

    // `async fn` では、画面のスレッドの外で動かせる（`Send`）と約束できない。
    #[allow(clippy::manual_async_fn)]
    fn load(light: bool, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { Arc::new(RenderImage::new(vec![Frame::new(contour(light))])) }
    }
}

/// 0から1の、決まった乱数。`cells` ごとに繰り返す。
fn noise(x: usize, y: usize, cells: usize) -> f32 {
    let mut mixed = ((x % cells) as u32)
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(((y % cells) as u32).wrapping_mul(0x85eb_ca77))
        .wrapping_add((cells as u32).wrapping_mul(0xc2b2_ae3d));
    for shift in [15, 13, 16] {
        mixed ^= mixed >> shift;
        mixed = mixed.wrapping_mul(0x2c1b_3c6d);
    }
    (mixed >> 8) as f32 / (1 << 24) as f32
}

/// なだらかな起伏。端と端がつながる。
fn height(x: usize, y: usize) -> f32 {
    let layer = |cells: usize| {
        let place = |at: usize| {
            let at = at as f32 * cells as f32 / PIXELS as f32;
            let (cell, t) = (at as usize, at.fract());
            (cell, t * t * t * (t * (t * 6. - 15.) + 10.))
        };
        let ((column, tx), (row, ty)) = (place(x), place(y));
        let mix = |from: f32, to: f32, t: f32| from + (to - from) * t;
        let line = |row| mix(noise(column, row, cells), noise(column + 1, row, cells), tx);
        mix(line(row), line(row + 1), ty)
    };
    layer(4) * 0.72 + layer(9) * 0.28
}

fn contour(light: bool) -> RgbaImage {
    let heights: Vec<f32> = (0..PIXELS * PIXELS)
        .map(|ix| height(ix % PIXELS, ix / PIXELS) * LEVELS)
        .collect();
    let at = |x: usize, y: usize| heights[(y % PIXELS) * PIXELS + x % PIXELS];
    let (tone, strength) = if light { (255, 26.) } else { (0, 27.) };
    RgbaImage::from_fn(PIXELS as u32, PIXELS as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let here = at(x, y);
        let slope = (at(x + 1, y) - here).hypot(at(x, y + 1) - here).max(1e-5);
        // いちばん近い段の境までの、画素で測った距離。
        let near = (here - here.round()).abs() / slope;
        // 4本に1本は、地図のように太くする。
        let width = if (here.round() as i32) % 4 == 0 {
            1.4
        } else {
            0.9
        };
        let alpha = (width - near).clamp(0., 1.) * strength;
        Rgba([tone, tone, tone, alpha as u8])
    })
}

/// 等高線で埋める。`from` は、模様の始まる所。
pub fn paint_contour(
    area: Bounds<Pixels>,
    from: Point<Pixels>,
    light: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(picture) = window.use_asset::<Contour>(&light, cx) else {
        return;
    };
    let scale = window.scale_factor();
    let length = PIXELS as f32 / scale;
    let snap = |at: Pixels| (at.as_f32() * scale).round() / scale;
    let start = |area: Pixels, from: Pixels| {
        let (area, from) = (area.as_f32(), snap(from));
        from + ((area - from) / length).floor() * length
    };
    let (left, top) = (start(area.left(), from.x), start(area.top(), from.y));
    window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
        let mut y = top;
        while y < area.bottom().as_f32() {
            let mut x = left;
            while x < area.right().as_f32() {
                let tile = Bounds::new(point(px(x), px(y)), size(px(length), px(length)));
                // 失敗するのは描画の仕組みが画像を受け取れないときだけで、飾りがなくなるだけ。
                let _ = window.paint_image(tile, tile, px(0.).into(), picture.clone(), 0, false);
                x += length;
            }
            y += length;
        }
    });
}

/// 方眼と、交わる所の「＋」。`step` は画面での1マス。
pub fn paint_grid(
    area: Bounds<Pixels>,
    from: Point<Pixels>,
    step: f32,
    (line, cross): (Hsla, Hsla),
    window: &mut Window,
) {
    const ARM: f32 = 4.;
    let places = |start: Pixels, end: Pixels, from: Pixels| {
        let first = ((start - from).as_f32() / step).ceil();
        let count = ((end - from).as_f32() / step - first).floor().max(-1.) as i32;
        (0..=count).map(move |ix| (from + px((first + ix as f32) * step)).round())
    };
    let columns: Vec<_> = places(area.left(), area.right(), from.x).collect();
    let rows: Vec<_> = places(area.top(), area.bottom(), from.y).collect();
    let mut paint = |x, y, width, height, color| {
        let line = Bounds::new(point(x, y), size(width, height));
        window.paint_quad(fill(line, color));
    };
    for &x in &columns {
        paint(x, area.top(), px(1.), area.size.height, line);
    }
    for &y in &rows {
        paint(area.left(), y, area.size.width, px(1.), line);
    }
    for &x in &columns {
        for &y in &rows {
            paint(x - px(ARM), y, px(ARM * 2. + 1.), px(1.), cross);
            paint(x, y - px(ARM), px(1.), px(ARM * 2. + 1.), cross);
        }
    }
}

/// ページの地。
pub fn backdrop(cx: &App) -> Option<impl IntoElement + use<>> {
    let theme = theme(cx);
    let colors = (theme.pattern, theme.groove);
    theme.is_survey().then(|| {
        canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                paint_contour(area, area.origin, false, window, cx);
                paint_grid(area, area.origin, GRID, colors, window);
            },
        )
        .absolute()
        .inset_0()
    })
}

/// サイドバーの地。
pub fn rail_backdrop(cx: &App) -> Option<impl IntoElement + use<>> {
    theme(cx).is_survey().then(|| {
        canvas(
            |_, _, _| {},
            |area, _, window, cx| paint_contour(area, area.origin, true, window, cx),
        )
        .absolute()
        .inset_0()
    })
}

/// カードの角の目印。左上は札、ほかは点。
pub fn corner_marks(cx: &App) -> Option<impl IntoElement + use<>> {
    let theme = theme(cx);
    let (tab, dot) = (theme.mark, theme.groove);
    theme.is_survey().then(|| {
        canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let mut mark = |x, y, width: f32, height: f32, color| {
                    let bounds = Bounds::new(point(x, y), size(px(width), px(height)));
                    window.paint_quad(fill(bounds, color));
                };
                mark(area.left() + px(14.), area.top() - px(1.), 30., 3., tab);
                mark(area.left() + px(46.), area.top() - px(1.), 3., 3., tab);
                let (right, bottom) = (area.right() - px(8.), area.bottom() - px(8.));
                mark(right, area.top() + px(5.), 3., 3., dot);
                mark(right, bottom, 3., 3., dot);
                mark(area.left() + px(5.), bottom, 3., 3., dot);
            },
        )
        .absolute()
        .inset_0()
    })
}

/// 選んでいるものを、四隅から囲む線。`open` は、外へ開いた長さ。
pub fn paint_brackets(
    area: Bounds<Pixels>,
    open: f32,
    length: f32,
    color: Hsla,
    window: &mut Window,
) {
    const WIDTH: f32 = 2.;
    let area = area.dilate(px(open));
    for (width, height) in [(length, WIDTH), (WIDTH, length)] {
        let line = size(px(width), px(height));
        for x in [area.left(), area.right() - line.width] {
            for y in [area.top(), area.bottom() - line.height] {
                window.paint_quad(fill(Bounds::new(point(x, y), line), color));
            }
        }
    }
}

/// 見出しの前に置く、斜めの3本線。
pub fn slashes(cx: &App) -> Option<impl IntoElement + use<>> {
    const WIDTH: f32 = 30.;
    const HEIGHT: f32 = 18.;
    let theme = theme(cx);
    let colors = [theme.mark, theme.mark, theme.accent];
    theme.is_survey().then(|| {
        canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                const THICK: f32 = 6.;
                const LEAN: f32 = 7.;
                for (ix, color) in colors.into_iter().enumerate() {
                    let left = area.left() + px(ix as f32 * 8.5);
                    let mut path = PathBuilder::fill();
                    path.move_to(point(left + px(LEAN), area.top()));
                    path.line_to(point(left + px(LEAN + THICK), area.top()));
                    path.line_to(point(left + px(THICK), area.bottom()));
                    path.line_to(point(left, area.bottom()));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            },
        )
        .flex_shrink_0()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .mr(px(4.))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contour_continues_across_its_edges() {
        for at in (0..PIXELS).step_by(37) {
            let near = |a: f32, b: f32| (a - b).abs() < 0.02;
            assert!(near(height(0, at), height(PIXELS - 1, at)), "{at}");
            assert!(near(height(at, 0), height(at, PIXELS - 1)), "{at}");
        }
        let picture = contour(true);
        let drawn = picture.pixels().filter(|pixel| pixel[3] > 0).count();
        let share = drawn as f32 / picture.pixels().len() as f32;
        assert!((0.01..0.2).contains(&share), "線の割合: {share}");
    }
}
