//! ピンと、ピンを結ぶ紐。

use std::collections::HashMap;

use gpui::{
    Bounds, BoxShadow, Hsla, PathBuilder, Pixels, Point, SpringConfig, SpringState, Window, black,
    fill, point, px, rgb, size, transparent_black, white,
};

use crate::domain::{Scrap, Spot, Yarn};

/// たるんだ紐の揺れ。少し揺れてから止まる。
const SWING: SpringConfig = SpringConfig::new(150., 8.5, 1.);
const COLOR: u32 = 0xc4212b;

/// 両端と、間を引っぱる点。
#[derive(Clone, Copy)]
pub struct Curve {
    from: Spot,
    pull: Spot,
    to: Spot,
}

impl Curve {
    /// 止まっているときの、重さでたるんだ形。
    pub fn at_rest(from: Spot, to: Spot) -> Curve {
        let length = (to.x - from.x).hypot(to.y - from.y);
        let sag = (length * 0.13 + 14.).min(110.);
        let pull = Spot::new((from.x + to.x) / 2., (from.y + to.y) / 2. + sag);
        Curve { from, pull, to }
    }

    pub fn point(&self, t: f32) -> Spot {
        let mix = |from: f32, pull: f32, to: f32| {
            (1. - t) * (1. - t) * from + 2. * t * (1. - t) * pull + t * t * to
        };
        Spot::new(
            mix(self.from.x, self.pull.x, self.to.x),
            mix(self.from.y, self.pull.y, self.to.y),
        )
    }

    pub fn distance(&self, spot: Spot) -> f32 {
        const STEPS: usize = 32;
        let points = (0..=STEPS).map(|ix| self.point(ix as f32 / STEPS as f32));
        let points: Vec<Spot> = points.collect();
        let lengths = points.windows(2).map(|ends| {
            let (from, to) = (ends[0], ends[1]);
            let (dx, dy) = (to.x - from.x, to.y - from.y);
            let along =
                ((spot.x - from.x) * dx + (spot.y - from.y) * dy) / (dx * dx + dy * dy).max(0.001);
            let along = along.clamp(0., 1.);
            (from.x + dx * along - spot.x).hypot(from.y + dy * along - spot.y)
        });
        lengths.fold(f32::MAX, f32::min)
    }

    /// `place` は、ボードの場所を画面の場所にする。
    pub fn paint(
        &self,
        place: impl Fn(Spot) -> Point<Pixels>,
        zoom: f32,
        strong: bool,
        window: &mut Window,
    ) {
        let (from, pull, to) = (place(self.from), place(self.pull), place(self.to));
        let width = (2.9 * zoom).clamp(1.2, 5.) * if strong { 1.5 } else { 1. };
        let mut stroke = |width: f32, drop: f32, dash: Option<f32>, color: Hsla| {
            let mut path = PathBuilder::stroke(px(width));
            if let Some(dash) = dash {
                path = path.dash_array(&[px(dash), px(dash * 1.3)]);
            }
            let drop = point(px(drop * 0.35), px(drop));
            path.move_to(from + drop);
            path.curve_to(to + drop, pull + drop);
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        stroke(
            width * 1.15,
            4.5 * zoom.min(1.5),
            None,
            black().opacity(0.26),
        );
        stroke(width, 0., None, rgb(COLOR).into());
        // よった糸に見えるように、明るい筋を途切れ途切れに重ねる。
        let shine = Hsla::from(rgb(0xff8a86)).opacity(0.62);
        stroke(width * 0.36, -width * 0.18, Some(width * 1.15), shine);
    }
}

/// 揺れている紐の、いまの形。
#[derive(Default)]
pub struct Swings(HashMap<Yarn, [SpringState; 2]>);

impl Swings {
    /// 時間を進め、まだ揺れていれば `true`。
    pub fn advance(
        &mut self,
        yarns: impl Iterator<Item = (Yarn, Spot, Spot)>,
        elapsed: f32,
        still: bool,
    ) -> bool {
        let mut moving = false;
        let mut next = HashMap::new();
        for (yarn, from, to) in yarns {
            let goal = Curve::at_rest(from, to).pull;
            let rest = |position| SpringState {
                position,
                velocity: 0.,
            };
            // 結んだばかりの紐は、ぴんと張った所から垂れる。
            let start = [rest(goal.x), rest((from.y + to.y) / 2.)];
            let mut state = self.0.get(&yarn).copied().unwrap_or(start);
            for (state, goal) in state.iter_mut().zip([goal.x, goal.y]) {
                *state = SWING.step(*state, goal, elapsed);
                if still || SWING.is_settled(*state, goal, 0.15) {
                    *state = rest(goal);
                } else {
                    moving = true;
                }
            }
            next.insert(yarn, state);
        }
        self.0 = next;
        moving
    }

    /// はじめから落ち着いた形で現れるようにする。
    pub fn settle(&mut self, yarns: impl Iterator<Item = (Yarn, Spot, Spot)>) {
        self.advance(yarns, 0., true);
    }

    pub fn curve(&self, yarn: Yarn, from: Spot, to: Spot) -> Curve {
        match self.0.get(&yarn) {
            Some([x, y]) => Curve {
                from,
                pull: Spot::new(x.position, y.position),
                to,
            },
            None => Curve::at_rest(from, to),
        }
    }
}

/// 画びょうの色。何を留めているかで決まる。
fn pin_color(scrap: &Scrap) -> Hsla {
    Hsla::from(rgb(match scrap {
        Scrap::Photo { .. } => 0xd8323a,
        Scrap::Link { .. } => 0x2a76d8,
        Scrap::Note { .. } => 0x2f9e58,
    }))
}

/// `tied` なら、根元に紐が巻いてある。
pub fn paint_pin(
    at: Point<Pixels>,
    scrap: &Scrap,
    zoom: f32,
    tied: bool,
    strong: bool,
    window: &mut Window,
) {
    let radius = (7.6 * zoom).clamp(2.2, 13.) * if strong { 1.25 } else { 1. };
    let color = pin_color(scrap);
    let circle = |x: f32, y: f32, share: f32| {
        let center = at + point(px(radius * x), px(radius * y));
        let across = px(radius * share * 2.);
        Bounds::centered_at(center, size(across, across))
    };
    let base = circle(0., 0., 1.);
    let shadow = BoxShadow::new(px(radius * 0.35), px(radius * 0.7), black().opacity(0.5))
        .blur_radius(px(radius * 0.8));
    window.paint_drop_shadows(base, px(radius).into(), &[shadow]);
    if tied {
        let ring = circle(0., 0.12, 1.28);
        let mut knot = fill(ring, transparent_black())
            .corner_radii(ring.size.width / 2.)
            .border_widths(px((radius * 0.36).max(1.)));
        knot.border_color = rgb(COLOR).into();
        window.paint_quad(knot);
    }
    let mut dot = |bounds: Bounds<Pixels>, color: Hsla| {
        window.paint_quad(fill(bounds, color).corner_radii(bounds.size.width / 2.));
    };
    dot(base, color.blend(black().opacity(0.34)));
    dot(circle(-0.06, -0.12, 0.84), color);
    dot(
        circle(-0.1, -0.18, 0.56),
        color.blend(white().opacity(0.16)),
    );
    dot(circle(-0.3, -0.38, 0.2), white().opacity(0.85));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yarn_hangs_and_can_be_pointed_at() {
        let (from, to) = (Spot::new(0., 0.), Spot::new(400., 0.));
        let curve = Curve::at_rest(from, to);
        assert_eq!(curve.point(0.), from);
        let middle = curve.point(0.5);
        assert!(middle.x == 200. && middle.y > 20.);
        assert!(curve.distance(middle) < 0.5);
        assert!(curve.distance(middle.shifted(0., 30.)) > 25.);
        assert!(curve.distance(Spot::new(-50., 0.)) >= 49.);
    }

    #[test]
    fn a_new_yarn_drops_from_a_straight_line_and_settles() {
        let yarn = Yarn::new(1, 2).unwrap();
        let ends = (Spot::new(0., 0.), Spot::new(400., 0.));
        let tied = || std::iter::once((yarn, ends.0, ends.1));
        let mut swings = Swings::default();
        assert!(swings.advance(tied(), 0.001, false));
        let low = |swings: &Swings| swings.curve(yarn, ends.0, ends.1).point(0.5).y;
        assert!(low(&swings) < 2.);
        let mut frames = 0;
        while swings.advance(tied(), 1. / 60., false) {
            frames += 1;
            assert!(frames < 300, "止まらない");
        }
        assert_eq!(low(&swings), Curve::at_rest(ends.0, ends.1).point(0.5).y);
        swings.advance(std::iter::empty(), 0., false);
        assert!(swings.0.is_empty(), "外した紐は忘れる");
    }
}
