//! ボードのどこを、どれだけの大きさで見ているか。

use gpui::{Bounds, Pixels, Point, Size, point, px};

use crate::domain::Spot;

const MIN_ZOOM: f32 = 0.2;
const MAX_ZOOM: f32 = 2.5;

/// 貼ってあるものを囲む、左上と右下。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub min: Spot,
    pub max: Spot,
}

impl Extent {
    pub fn join(self, other: Extent) -> Extent {
        Extent {
            min: Spot::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Spot::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: Spot,
    /// 画面の1ピクセルにあたる、ボードの長さ。拡大率の逆数。中央と同じ割合で動かすと、
    /// 拡大している間も、マウスの下にあるものがずれない。
    pub span: f32,
}

impl View {
    pub fn zoom(self) -> f32 {
        1. / self.span
    }

    pub fn to_screen(self, area: Bounds<Pixels>, spot: Spot) -> Point<Pixels> {
        let center = area.center();
        point(
            center.x + px((spot.x - self.center.x) / self.span),
            center.y + px((spot.y - self.center.y) / self.span),
        )
    }

    pub fn to_board(self, area: Bounds<Pixels>, at: Point<Pixels>) -> Spot {
        let from = at - area.center();
        self.center
            .shifted(from.x.as_f32() * self.span, from.y.as_f32() * self.span)
    }

    /// `at` の下にあるものを動かさずに、拡大や縮小をする。
    pub fn zoomed(self, area: Bounds<Pixels>, at: Point<Pixels>, by: f32) -> View {
        let span = (self.span / by).clamp(1. / MAX_ZOOM, 1. / MIN_ZOOM);
        let (fixed, from) = (self.to_board(area, at), at - area.center());
        View {
            center: fixed.shifted(-from.x.as_f32() * span, -from.y.as_f32() * span),
            span,
        }
    }

    /// 貼ってあるものがすべて入る見方。`zoom` は、許す拡大率。
    pub fn around(
        extent: Option<Extent>,
        size: Size<Pixels>,
        margin: f32,
        zoom: (f32, f32),
    ) -> View {
        let Some(Extent { min, max }) = extent else {
            return View {
                center: Spot::default(),
                span: 1. / zoom.1,
            };
        };
        let across = |length: f32, room: Pixels| length / (room.as_f32() - margin * 2.).max(1.);
        let span = across(max.x - min.x, size.width).max(across(max.y - min.y, size.height));
        View {
            center: Spot::new((min.x + max.x) / 2., (min.y + max.y) / 2.),
            span: span.clamp(1. / zoom.1, 1. / zoom.0),
        }
    }

    /// 何もない所まで行って、迷子にならないようにする。
    pub fn kept_near(self, extent: Option<Extent>, size: Size<Pixels>) -> View {
        let (min, max) = extent.map_or_else(Default::default, |found| (found.min, found.max));
        let reach = |length: Pixels| length.as_f32() * self.span * 0.4;
        let (x, y) = (reach(size.width), reach(size.height));
        View {
            center: Spot::new(
                self.center.x.clamp(min.x - x, max.x + x),
                self.center.y.clamp(min.y - y, max.y + y),
            ),
            span: self.span,
        }
    }

    /// `goal` へ、`share` の割合だけ近づく。
    pub fn toward(self, goal: View, share: f32) -> View {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        View {
            center: Spot::new(
                mix(self.center.x, goal.center.x),
                mix(self.center.y, goal.center.y),
            ),
            span: mix(self.span, goal.span),
        }
    }

    /// 違いが、画面では見えないほど小さい。
    pub fn is_near(self, goal: View) -> bool {
        let off = |a: f32, b: f32| (a - b).abs() / goal.span;
        off(self.center.x, goal.center.x) < 0.2
            && off(self.center.y, goal.center.y) < 0.2
            && (self.span / goal.span - 1.).abs() < 0.0005
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn area() -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)))
    }

    #[test]
    fn zooming_keeps_what_is_under_the_mouse() {
        let view = View {
            center: Spot::new(30., -20.),
            span: 1.,
        };
        let at = point(px(180.), px(420.));
        let under = view.to_board(area(), at);
        let goal = view.zoomed(area(), at, 1.6);
        assert!((goal.zoom() - 1.6).abs() < 0.001);
        for share in [0., 0.3, 0.7, 1.] {
            let now = view.toward(goal, share).to_board(area(), at);
            assert!((now.x - under.x).hypot(now.y - under.y) < 0.01, "{share}");
        }
        assert_eq!(view.zoomed(area(), at, 100.).zoom(), MAX_ZOOM);
        let spot = Spot::new(7., 8.);
        let back = view.to_board(area(), view.to_screen(area(), spot));
        assert!((back.x - spot.x).abs() + (back.y - spot.y).abs() < 0.001);
    }

    #[test]
    fn everything_fits_and_the_board_cannot_be_lost() {
        let extent = Some(Extent {
            min: Spot::new(-1000., 0.),
            max: Spot::new(1000., 400.),
        });
        let size = area().size;
        let view = View::around(extent, size, 40., (0.1, 1.));
        let left = view.to_screen(area(), Spot::new(-1000., 0.));
        assert!((left.x - px(140.)).abs() < px(0.1));
        let far = View {
            center: Spot::new(9e6, -9e6),
            span: 1.,
        };
        let kept = far.kept_near(extent, size);
        assert_eq!(kept.center, Spot::new(1000. + 320., -240.));
        assert_eq!(
            View::around(None, size, 40., (0.1, 1.)).center,
            Spot::default()
        );
    }
}
