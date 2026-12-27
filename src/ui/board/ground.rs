//! ボードの地と枠。貼ってあるものと一緒に動き、拡大しても目の細かさが保たれる。

use gpui::{
    App, Bounds, BoxShadow, ContentMask, Pixels, Point, Window, black, fill, point, px, size,
    transparent_black,
};

use super::camera::View;
use crate::domain::Spot;
use crate::ui::components::glass::Pane;
use crate::ui::components::survey::{paint_contour, paint_grid};
use crate::ui::theme::{BoardLook, theme};

/// 目の間隔。ボードの上での長さと、画面でこれより細かくしない長さ。
const DOTS: (f32, f32) = (24., 20.);
const GRID: (f32, f32) = (40., 60.);
/// マウスのまわりで、点がふくらむ範囲。
const REACH: f32 = 130.;

/// 角の丸さに対する、中身を描き始める所。四角いままの角が、丸い枠の下に隠れる。
fn inset(radius: f32) -> f32 {
    radius * 0.3
}

pub fn frame_width(radius: f32) -> f32 {
    inset(radius) + 1.5
}

/// 枠の内側だけに描く。
pub fn inside_frame(
    area: Bounds<Pixels>,
    radius: f32,
    window: &mut Window,
    paint: impl FnOnce(&mut Window),
) {
    let bounds = area.dilate(px(-inset(radius)));
    window.with_content_mask(Some(ContentMask { bounds }), paint);
}

/// 画面での目の間隔と、細かいほうの目の濃さ。拡大につれて、細かい目が間に少しずつ現れる。
fn lattice((length, least): (f32, f32), zoom: f32) -> (f32, f32) {
    let step = length * zoom;
    let step = step * 2_f32.powf((least / step).log2().ceil());
    (step, ((step - least) / least * 1.6).clamp(0., 1.))
}

/// `pointer` は、まわりの点をふくらませる所。
pub fn paint_ground(
    area: Bounds<Pixels>,
    radius: f32,
    view: View,
    pointer: Option<Point<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) {
    let theme = theme(cx);
    let (look, ground, ink, accent) = (
        theme.style.board,
        theme.board,
        theme.board_ink,
        theme.accent,
    );
    let from = view.to_screen(area, Spot::default());
    if look == BoardLook::Glass {
        Pane::sunken().paint(area, radius, window, cx);
    }
    inside_frame(area, radius, window, |window| {
        if look != BoardLook::Glass {
            window.paint_quad(fill(area, ground));
        }
        match look {
            BoardLook::Paper | BoardLook::Glass => {
                let (step, fine) = lattice(DOTS, view.zoom());
                let first =
                    |start: Pixels, from: Pixels| ((start - from).as_f32() / step).floor() as i32;
                let (left, top) = (first(area.left(), from.x), first(area.top(), from.y));
                let count = |length: Pixels| (length.as_f32() / step).ceil() as i32 + 1;
                for row in top..=top + count(area.size.height) {
                    for column in left..=left + count(area.size.width) {
                        let coarse = row % 2 == 0 && column % 2 == 0;
                        let shown = if coarse { 1. } else { fine };
                        if shown < 0.03 {
                            continue;
                        }
                        let at = from + point(px(column as f32 * step), px(row as f32 * step));
                        let near = pointer.map_or(0., |pointer| {
                            let far = (at - pointer).magnitude() as f32;
                            (1. - far / REACH).clamp(0., 1.)
                        });
                        let across = px(2.4 + 3. * near * near);
                        let dot = Bounds::centered_at(at, size(across, across));
                        let color = ink.blend(accent.opacity(near * 0.8)).opacity(shown);
                        window.paint_quad(fill(dot, color).corner_radii(across / 2.));
                    }
                }
            }
            BoardLook::Panel => {
                paint_contour(area, from, false, window, cx);
                let (step, fine) = lattice(GRID, view.zoom());
                let line = ink.opacity(0.45);
                let faded = (line.opacity(fine), ink.opacity(fine));
                paint_grid(area, from, step, faded, window);
                paint_grid(area, from, step * 2., (line, ink), window);
            }
        }
    });
}

/// 地の四角い角を、丸い角の下に隠す枠。
pub fn paint_frame(area: Bounds<Pixels>, radius: f32, window: &mut Window, cx: &App) {
    let theme = theme(cx);
    if theme.style.board == BoardLook::Glass {
        // 地のガラスに、縁も角の丸みも描いてある。
        return;
    }
    let width = frame_width(radius);
    // 地が、枠より少しだけ奥に見える。
    let shade = |down: f32, blur: f32, ink: f32| {
        BoxShadow::new(px(0.), px(down), black().opacity(ink))
            .blur_radius(px(blur))
            .inset()
    };
    let strength = if theme.dark { 2.5 } else { 1. };
    window.paint_inset_shadows(
        area.dilate(px(-width)),
        px((radius - width).max(1.)).into(),
        &[
            shade(1., 2., 0.1 * strength),
            shade(2., 9., 0.08 * strength),
        ],
    );
    let mut frame = fill(area, transparent_black())
        .corner_radii(px(radius))
        .border_widths(px(width));
    frame.border_color = match theme.style.board {
        BoardLook::Paper | BoardLook::Glass => theme.card,
        BoardLook::Panel => theme.mark,
    };
    window.paint_quad(frame);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lattice_keeps_its_fineness_and_never_jumps() {
        for ix in 0..200 {
            let zoom = 0.04 * 1.03_f32.powi(ix);
            let (step, fine) = lattice(DOTS, zoom);
            assert!(
                (DOTS.1 * 0.999..DOTS.1 * 2.001).contains(&step),
                "{zoom}: {step}"
            );
            // 段が変わるところでは、新しい目がまだ見えていないか、もう見えきっている。
            let (next, later) = lattice(DOTS, zoom * 1.001);
            assert!(next > step || (fine > 0.98 && later < 0.02), "{zoom}");
        }
    }
}
