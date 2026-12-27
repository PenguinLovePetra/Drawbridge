//! 紐や線と、その両端のピンや口。
//!
//! 紙のボードでは、画びょうの間に紐がたるむ。札のボードでは、札の縁の口から口へ線を引く。

use std::collections::HashMap;

use gpui::{
    Bounds, BoxShadow, Hsla, PathBuilder, Pixels, Point, SpringConfig, SpringState, Window, black,
    fill, point, px, rgb, size, transparent_black, white,
};

use super::camera::Extent;
use super::route::{Side, flowing, square, walked};
use super::wall::Wall;
use crate::domain::{Scrap, Spot, Yarn};
use crate::ui::theme::BoardLook;

/// たるんだ紐の揺れ。少し揺れてから止まる。
const SWING: SpringConfig = SpringConfig::new(150., 8.5, 1.);
const COLOR: u32 = 0xc4212b;
/// 札をつなぐ線と、選んでいるときの色。
const WIRE: u32 = 0x141618;
const LIT: u32 = 0xffee00;
/// 結んだ線が、相手に届くまでの秒数。
const GROWTH: f32 = 0.32;

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// 両端と、間を引っぱる点。
    Hang { from: Spot, pull: Spot, to: Spot },
    /// 通る点の並び。
    Path(Vec<Spot>),
}

impl Curve {
    /// 重さでたるんで、止まった形。
    fn hanging(from: Spot, to: Spot) -> Curve {
        let length = (to.x - from.x).hypot(to.y - from.y);
        let sag = (length * 0.13 + 14.).min(110.);
        let pull = Spot::new((from.x + to.x) / 2., (from.y + to.y) / 2. + sag);
        Curve::Hang { from, pull, to }
    }

    /// 引いている途中の線。`from` の `leave` の口から、マウスの先か、その下にある札まで。
    pub fn loose(wall: &Wall, from: i64, leave: Option<Side>, at: Spot) -> Option<Curve> {
        let piece = wall.piece(from)?;
        if wall.look() == BoardLook::Paper {
            return Some(Curve::hanging(piece.pinned.spot, at));
        }
        let aimed = wall.aimed(at).filter(|&id| id != from);
        let to = aimed.and_then(|id| Some(wall.piece(id)?.extent()));
        let to = to.unwrap_or(Extent { min: at, max: at });
        Some(Curve::Path(match wall.look() {
            BoardLook::Glass => flowing(piece.extent(), to, leave, &wall.extents()),
            _ => square(piece.extent(), to, leave, &wall.extents(), &[]),
        }))
    }

    fn points(&self) -> Vec<Spot> {
        match self {
            Curve::Path(points) => points.clone(),
            Curve::Hang { from, pull, to } => {
                const STEPS: usize = 32;
                let point = |t: f32| {
                    let mix = |from: f32, pull: f32, to: f32| {
                        (1. - t) * (1. - t) * from + 2. * t * (1. - t) * pull + t * t * to
                    };
                    Spot::new(mix(from.x, pull.x, to.x), mix(from.y, pull.y, to.y))
                };
                (0..=STEPS)
                    .map(|ix| point(ix as f32 / STEPS as f32))
                    .collect()
            }
        }
    }

    /// 道のりの真ん中。
    pub fn middle(&self) -> Spot {
        let half = walked(&self.points(), 0.5);
        half.last().copied().unwrap_or_default()
    }

    /// 両端にある口。
    pub fn ports(&self) -> Option<[Spot; 2]> {
        match self {
            Curve::Path(points) => Some([*points.first()?, *points.last()?]),
            Curve::Hang { .. } => None,
        }
    }

    pub fn distance(&self, spot: Spot) -> f32 {
        let points = self.points();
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

    /// `place` は、ボードの場所を画面の場所にする。`share` は、伸びた割合。
    pub fn paint(
        &self,
        place: impl Fn(Spot) -> Point<Pixels>,
        zoom: f32,
        strong: bool,
        share: f32,
        look: BoardLook,
        window: &mut Window,
    ) {
        match self {
            Curve::Hang { from, pull, to } => {
                paint_yarn(place(*from), place(*pull), place(*to), zoom, strong, window);
            }
            Curve::Path(points) => {
                let points = walked(points, share).into_iter().map(place).collect();
                match look {
                    BoardLook::Glass => paint_light(points, zoom, strong, window),
                    _ => paint_wire(points, zoom, strong, window),
                }
            }
        }
    }
}

fn paint_yarn(
    from: Point<Pixels>,
    pull: Point<Pixels>,
    to: Point<Pixels>,
    zoom: f32,
    strong: bool,
    window: &mut Window,
) {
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
    let shade = black().opacity(0.26);
    stroke(width * 1.15, 4.5 * zoom.min(1.5), None, shade);
    stroke(width, 0., None, rgb(COLOR).into());
    // よった糸に見えるように、明るい筋を途切れ途切れに重ねる。
    let shine = Hsla::from(rgb(0xff8a86)).opacity(0.62);
    stroke(width * 0.36, -width * 0.18, Some(width * 1.15), shine);
}

fn stroke(points: &[Point<Pixels>], width: f32, color: Hsla, window: &mut Window) {
    let [first, rest @ ..] = points else {
        return;
    };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(*first);
    for &point in rest {
        path.line_to(point);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// 直角の角を、小さく斜めに落とす。
fn chamfered(points: &[Point<Pixels>], cut: f32) -> Vec<Point<Pixels>> {
    let mut path = Vec::with_capacity(points.len() * 2);
    for (ix, &corner) in points.iter().enumerate() {
        let sides = [ix.checked_sub(1), Some(ix + 1)].map(|ix| points.get(ix?).copied());
        let [Some(before), Some(after)] = sides else {
            path.push(corner);
            continue;
        };
        for side in [before, after] {
            let along = side - corner;
            let length = along.magnitude() as f32;
            path.push(corner + along * (cut.min(length / 2.) / length.max(0.01)));
        }
    }
    path
}

fn paint_wire(points: Vec<Point<Pixels>>, zoom: f32, strong: bool, window: &mut Window) {
    let width = (2.4 * zoom).clamp(1.3, 3.6);
    let points = chamfered(&points, 7. * zoom);
    let ink = Hsla::from(rgb(WIRE));
    if strong {
        stroke(&points, width * 2.9, ink, window);
        stroke(&points, width * 1.5, rgb(LIT).into(), window);
    } else {
        stroke(&points, width, ink, window);
    }
}

fn paint_light(points: Vec<Point<Pixels>>, zoom: f32, strong: bool, window: &mut Window) {
    let width = (2.6 * zoom).clamp(1.4, 4.) * if strong { 1.4 } else { 1. };
    for (share, alpha) in [(5., 0.08), (3., 0.14), (1., 0.92)] {
        stroke(&points, width * share, white().opacity(alpha), window);
    }
}

/// いま見えている紐や線の形。
#[derive(Default)]
pub struct Lines {
    curves: HashMap<Yarn, Line>,
    /// 道筋を決めたときの、札の並び。変わらなければ、探し直さない。
    laid: Option<Laid>,
}

/// 道筋を決めるもの。
#[derive(PartialEq)]
struct Laid {
    look: BoardLook,
    cards: Vec<(i64, Extent)>,
    yarns: Vec<Yarn>,
}

struct Line {
    curve: Curve,
    swing: [SpringState; 2],
    /// 相手まで伸びた割合。
    grown: f32,
}

impl Lines {
    /// 時間を進め、まだ動いていれば `true`。
    pub fn advance(&mut self, wall: &Wall, elapsed: f32, still: bool) -> bool {
        if wall.look() != BoardLook::Paper {
            self.lay(wall);
            let mut moving = false;
            for line in self.curves.values_mut() {
                line.grown = match still {
                    true => 1.,
                    false => (line.grown + elapsed / GROWTH).min(1.),
                };
                moving |= line.grown < 1.;
            }
            return moving;
        }
        if self.laid.take().is_some() {
            // 別のスタイルで引いた線は、揺れの続きにはならない。
            self.curves.clear();
        }
        let mut moving = false;
        let mut next = HashMap::new();
        for &yarn in &wall.yarns {
            let spot = |id| Some(wall.piece(id)?.pinned.spot);
            let (Some(from), Some(to)) = (spot(yarn.from), spot(yarn.to)) else {
                continue;
            };
            let Curve::Hang { pull: goal, .. } = Curve::hanging(from, to) else {
                continue;
            };
            let rest = |position| SpringState {
                position,
                velocity: 0.,
            };
            // 結んだばかりの紐は、ぴんと張った所から垂れる。
            let start = [rest(goal.x), rest((from.y + to.y) / 2.)];
            let mut swing = self.curves.get(&yarn).map_or(start, |line| line.swing);
            for (state, goal) in swing.iter_mut().zip([goal.x, goal.y]) {
                *state = SWING.step(*state, goal, elapsed);
                if still || SWING.is_settled(*state, goal, 0.15) {
                    *state = rest(goal);
                } else {
                    moving = true;
                }
            }
            let pull = Spot::new(swing[0].position, swing[1].position);
            let line = Line {
                curve: Curve::Hang { from, pull, to },
                swing,
                grown: 1.,
            };
            next.insert(yarn, line);
        }
        self.curves = next;
        moving
    }

    /// 札が動いていれば、道筋を決め直す。
    fn lay(&mut self, wall: &Wall) {
        let mut cards: Vec<_> = wall
            .pieces
            .iter()
            .map(|piece| (piece.pinned.id, piece.extent()))
            .collect();
        // 手前に持ってきただけなら、道筋は変わらない。
        cards.sort_by_key(|&(id, _)| id);
        let laid = Some(Laid {
            look: wall.look(),
            cards,
            yarns: wall.yarns.clone(),
        });
        if self.laid == laid {
            return;
        }
        self.laid = laid;
        let walls = wall.extents();
        let mut next: HashMap<Yarn, Line> = HashMap::new();
        for &yarn in &wall.yarns {
            let extent = |id| Some(wall.piece(id)?.extent());
            let (Some(from), Some(to)) = (extent(yarn.from), extent(yarn.to)) else {
                continue;
            };
            let path = match wall.look() {
                BoardLook::Glass => flowing(from, to, None, &walls),
                _ => {
                    // 同じ札から出る線は、途中まで重なって枝分かれしてよい。
                    let others = next
                        .iter()
                        .filter(|(other, _)| !(yarn.holds(other.from) || yarn.holds(other.to)));
                    let others = others.filter_map(|(_, line)| match &line.curve {
                        Curve::Path(points) => Some(points.as_slice()),
                        Curve::Hang { .. } => None,
                    });
                    square(from, to, None, &walls, &others.collect::<Vec<_>>())
                }
            };
            let line = Line {
                curve: Curve::Path(path),
                swing: [SpringState::default(); 2],
                grown: self.curves.get(&yarn).map_or(0., |line| line.grown),
            };
            next.insert(yarn, line);
        }
        self.curves = next;
    }

    /// はじめから落ち着いた形で現れるようにする。
    pub fn settle(&mut self, wall: &Wall) {
        self.advance(wall, 0., true);
    }

    pub fn get(&self, yarn: Yarn) -> Option<&Curve> {
        Some(&self.curves.get(&yarn)?.curve)
    }

    /// 紐と、その形と、伸びた割合。`wall` に結んである順に並ぶ。
    pub fn iter<'a>(&'a self, wall: &'a Wall) -> impl Iterator<Item = (Yarn, &'a Curve, f32)> {
        wall.yarns.iter().filter_map(|&yarn| {
            let line = self.curves.get(&yarn)?;
            // 走り出しは速く、届くところで緩める。
            Some((yarn, &line.curve, 1. - (1. - line.grown).powi(3)))
        })
    }
}

/// 結ぶものの呼び名。
pub fn thread_name(look: BoardLook) -> &'static str {
    match look {
        BoardLook::Paper => "紐",
        BoardLook::Panel | BoardLook::Glass => "線",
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

/// 札の縁にある、線をつなぐ口。`tied` なら、もう線がつながっている。
pub fn paint_port(
    at: Point<Pixels>,
    zoom: f32,
    tied: bool,
    strong: bool,
    look: BoardLook,
    window: &mut Window,
) {
    let grow = if strong { 1.35 } else { 1. };
    let mut dot = |across: f32, radius: f32, color: Hsla| {
        let bounds = Bounds::centered_at(at, size(px(across), px(across)));
        window.paint_quad(fill(bounds, color).corner_radii(px(radius)));
    };
    if look == BoardLook::Glass {
        let across = (11. * zoom).clamp(5., 16.) * grow;
        dot(across * 2., across, white().opacity(0.16));
        dot(
            across,
            across / 2.,
            white().opacity(if tied { 1. } else { 0.6 }),
        );
        return;
    }
    let across = (12. * zoom).clamp(5., 17.) * grow;
    let border = (2.4 * zoom).clamp(1.3, 3.6);
    let core = if strong { rgb(LIT).into() } else { white() };
    dot(across, 2., rgb(WIRE).into());
    dot(across - border * 2., 1., core);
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
    use crate::domain::{Board, Paper, Pinned};

    fn wall(look: BoardLook) -> Wall {
        let item = |id, x| Pinned {
            id,
            spot: Spot::new(x, 0.),
            scrap: Scrap::Note {
                text: "x".into(),
                paper: Paper::Yellow,
            },
        };
        let board = Board {
            items: vec![item(1, 0.), item(2, 400.)],
            yarns: vec![Yarn::new(1, 2).unwrap()],
        };
        Wall::new(board, look)
    }

    #[test]
    fn a_yarn_hangs_and_can_be_pointed_at() {
        let curve = Curve::hanging(Spot::new(0., 0.), Spot::new(400., 0.));
        let middle = curve.middle();
        assert!((middle.x - 200.).abs() < 1. && middle.y > 20.);
        assert!(curve.distance(middle) < 0.5);
        assert!(curve.distance(middle.shifted(0., 30.)) > 25.);
        assert!(curve.distance(Spot::new(-50., 0.)) >= 49.);
    }

    #[test]
    fn a_new_yarn_drops_from_a_straight_line_and_settles() {
        let mut wall = wall(BoardLook::Paper);
        let yarn = wall.yarns[0];
        let mut lines = Lines::default();
        assert!(lines.advance(&wall, 0.001, false));
        let low = |lines: &Lines| lines.get(yarn).unwrap().middle().y;
        assert!(low(&lines) < 2.);
        let mut frames = 0;
        while lines.advance(&wall, 1. / 60., false) {
            frames += 1;
            assert!(frames < 300, "止まらない");
        }
        let rest = Curve::hanging(Spot::new(0., 0.), Spot::new(400., 0.));
        assert_eq!(low(&lines), rest.middle().y);
        wall.yarns.clear();
        lines.advance(&wall, 0., false);
        assert!(lines.curves.is_empty(), "外した紐は忘れる");
    }

    #[test]
    fn a_new_line_grows_and_follows_the_cards() {
        for look in [BoardLook::Panel, BoardLook::Glass] {
            let mut wall = wall(look);
            let yarn = wall.yarns[0];
            let mut lines = Lines::default();
            assert!(lines.advance(&wall, 0.016, false));
            assert!(lines.iter(&wall).all(|(.., grown)| grown < 1.));
            lines.settle(&wall);
            assert!(!lines.advance(&wall, 0.016, false));
            let [from, to] = lines.get(yarn).unwrap().ports().unwrap();
            assert!(from.x > 0. && to.x < 400., "向かい合う口を選ぶ");

            wall.carry(1, Spot::new(800., 0.));
            assert!(
                !lines.advance(&wall, 0.016, false),
                "動かしても伸び直さない"
            );
            let [from, to] = lines.get(yarn).unwrap().ports().unwrap();
            assert!(from.x < 800. && to.x > 400., "近いほうの口に替わる");
        }
    }
}
