//! 札と札をつなぐ線の道筋。四辺の真ん中にある口から出て、ほかの札をよけて進む。

use super::camera::Extent;
use crate::domain::Spot;

/// 札の縁から、口の中心まで。
const GAP: f32 = 13.;
/// 口から、最初に曲がれる所まで。
const STUB: f32 = 20.;
/// 札の外を回るときの、札との間。
const DETOUR: f32 = 38.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    /// 札から離れる向き。
    fn way(self) -> (f32, f32) {
        match self {
            Side::Left => (-1., 0.),
            Side::Right => (1., 0.),
            Side::Top => (0., -1.),
            Side::Bottom => (0., 1.),
        }
    }

    /// 線をつなぐ口。大きさのないもの（マウスの先）では、その場所になる。
    pub fn port(self, Extent { min, max }: Extent) -> Spot {
        let (x, y) = self.way();
        let gap = if min == max { 0. } else { GAP };
        let half = ((max.x - min.x) / 2. + gap, (max.y - min.y) / 2. + gap);
        Spot::new((min.x + max.x) / 2., (min.y + max.y) / 2.).shifted(x * half.0, y * half.1)
    }
}

fn length(from: Spot, to: Spot) -> f32 {
    (to.x - from.x).hypot(to.y - from.y)
}

fn grown(Extent { min, max }: Extent, by: f32) -> Extent {
    Extent {
        min: min.shifted(-by, -by),
        max: max.shifted(by, by),
    }
}

/// 縦か横の線が、`wall` の中を通るか。
fn crosses(from: Spot, to: Spot, wall: Extent) -> bool {
    from.x.min(to.x) < wall.max.x
        && from.x.max(to.x) > wall.min.x
        && from.y.min(to.y) < wall.max.y
        && from.y.max(to.y) > wall.min.y
}

/// 同じ向きに続く点を省く。行った道を戻るなら `None`。
fn straightened(points: &[Spot]) -> Option<Vec<Spot>> {
    let mut path: Vec<Spot> = Vec::with_capacity(points.len());
    for &next in points {
        if path.last().is_some_and(|&last| length(last, next) < 0.5) {
            continue;
        }
        if let [.., before, last] = path[..] {
            let (a, b) = (
                (last.x - before.x, last.y - before.y),
                (next.x - last.x, next.y - last.y),
            );
            if (a.0 * b.1 - a.1 * b.0).abs() < 0.5 {
                if a.0 * b.0 + a.1 * b.1 < 0. {
                    return None;
                }
                path.pop();
            }
        }
        path.push(next);
    }
    (path.len() > 1).then_some(path)
}

/// 2つの線が、同じ所を重なって進む長さ。
fn overlap(a: [Spot; 2], b: [Spot; 2]) -> f32 {
    const NEAR: f32 = 5.;
    let shared = |a: (f32, f32), b: (f32, f32)| {
        (a.0.max(a.1).min(b.0.max(b.1)) - a.0.min(a.1).max(b.0.min(b.1))).max(0.)
    };
    let upright = |line: [Spot; 2]| (line[0].x - line[1].x).abs() < 0.5;
    match (upright(a), upright(b)) {
        (true, true) if (a[0].x - b[0].x).abs() < NEAR => {
            shared((a[0].y, a[1].y), (b[0].y, b[1].y))
        }
        (false, false) if (a[0].y - b[0].y).abs() < NEAR => {
            shared((a[0].x, a[1].x), (b[0].x, b[1].x))
        }
        _ => 0.,
    }
}

/// 直角に曲がりながら進む道。短く、曲がる回数が少なく、`walls` を通らないものを選ぶ。
/// `leave` は、出る口が決まっているとき。`others` は、重ねたくない線。
pub fn square(
    from: Extent,
    to: Extent,
    leave: Option<Side>,
    walls: &[Extent],
    others: &[&[Spot]],
) -> Vec<Spot> {
    const BEND: f32 = 45.;
    const CROSSING: f32 = 700.;
    let around = from.join(to);
    let mut best = (f32::MAX, vec![Side::Right.port(from), Side::Left.port(to)]);
    let mut consider = |points: &[Spot]| {
        let Some(path) = straightened(points) else {
            return;
        };
        let lines = || path.windows(2).map(|ends| [ends[0], ends[1]]);
        let mut cost = lines().map(|[a, b]| length(a, b)).sum::<f32>();
        cost += (path.len() - 2) as f32 * BEND;
        if cost >= best.0 {
            return;
        }
        for line in lines() {
            let crossed = walls
                .iter()
                .filter(|&&wall| crosses(line[0], line[1], grown(wall, GAP * 0.5)));
            cost += crossed.count() as f32 * CROSSING;
            let doubled = others
                .iter()
                .flat_map(|other| other.windows(2))
                .map(|other| overlap(line, [other[0], other[1]]))
                .sum::<f32>();
            cost += doubled * 1.5;
        }
        if cost < best.0 {
            best = (cost, path);
        }
    };
    for out in Side::ALL {
        if leave.is_some_and(|side| side != out) {
            continue;
        }
        for into in Side::ALL {
            let (start, end) = (out.port(from), into.port(to));
            let stub = |port: Spot, side: Side, length: f32| {
                port.shifted(side.way().0 * length, side.way().1 * length)
            };
            let free = to.min == to.max;
            let (a, b) = (
                stub(start, out, STUB),
                stub(end, into, if free { 0. } else { STUB }),
            );
            let xs = [
                a.x,
                b.x,
                (a.x + b.x) / 2.,
                around.min.x - DETOUR,
                around.max.x + DETOUR,
            ];
            for x in xs {
                consider(&[start, a, Spot::new(x, a.y), Spot::new(x, b.y), b, end]);
            }
            let ys = [
                a.y,
                b.y,
                (a.y + b.y) / 2.,
                around.min.y - DETOUR,
                around.max.y + DETOUR,
            ];
            for y in ys {
                consider(&[start, a, Spot::new(a.x, y), Spot::new(b.x, y), b, end]);
            }
        }
    }
    best.1
}

/// 口から口へ、なめらかに流れる道。細かい点の並びで返す。なるべく `walls` の裏を通らない。
pub fn flowing(from: Extent, to: Extent, leave: Option<Side>, walls: &[Extent]) -> Vec<Spot> {
    const STEPS: usize = 28;
    let free = to.min == to.max;
    let mut best = (f32::MAX, Vec::new());
    for out in Side::ALL {
        if leave.is_some_and(|side| side != out) {
            continue;
        }
        for into in Side::ALL {
            let (start, end) = (out.port(from), into.port(to));
            let far = length(start, end).max(1.);
            let (dx, dy) = ((end.x - start.x) / far, (end.y - start.y) / far);
            // 相手のほうを向いていない口ほど、選びにくくする。
            let away = 1. - (out.way().0 * dx + out.way().1 * dy);
            let back = 1. + (into.way().0 * dx + into.way().1 * dy);
            let cost = far + (away + back) * (40. + far * 0.35);
            if cost >= best.0 {
                continue;
            }
            let pull = (far * 0.45).clamp(24., 170.);
            let reach = if free { 0. } else { pull };
            let a = start.shifted(out.way().0 * pull, out.way().1 * pull);
            let b = end.shifted(into.way().0 * reach, into.way().1 * reach);
            let point = |t: f32| {
                let s = 1. - t;
                let mix = |p: [f32; 4]| {
                    s * s * s * p[0]
                        + 3. * s * s * t * p[1]
                        + 3. * s * t * t * p[2]
                        + t * t * t * p[3]
                };
                Spot::new(
                    mix([start.x, a.x, b.x, end.x]),
                    mix([start.y, a.y, b.y, end.y]),
                )
            };
            let points = (0..=STEPS).map(|ix| point(ix as f32 / STEPS as f32));
            let points: Vec<_> = points.collect();
            let hidden = points.iter().filter(|&&spot| {
                let inside = |wall: &Extent| crosses(spot, spot, *wall);
                walls.iter().any(inside)
            });
            let cost = cost + hidden.count() as f32 * 60.;
            if cost < best.0 {
                best = (cost, points);
            }
        }
    }
    best.1
}

/// 道のりの `share` まで進んだ所と、そこまでの点。
pub fn walked(points: &[Spot], share: f32) -> Vec<Spot> {
    let whole: f32 = points.windows(2).map(|ends| length(ends[0], ends[1])).sum();
    let mut left = whole * share.clamp(0., 1.);
    let mut path: Vec<Spot> = points.first().copied().into_iter().collect();
    for ends in points.windows(2) {
        let step = length(ends[0], ends[1]);
        if step >= left {
            let t = left / step.max(0.001);
            path.push(ends[0].shifted((ends[1].x - ends[0].x) * t, (ends[1].y - ends[0].y) * t));
            break;
        }
        left -= step;
        path.push(ends[1]);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(x: f32, y: f32) -> Extent {
        Extent {
            min: Spot::new(x, y),
            max: Spot::new(x + 200., y + 150.),
        }
    }

    fn check(path: &[Spot], walls: &[Extent]) {
        for ends in path.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let straight = (a.x - b.x).abs() < 0.01 || (a.y - b.y).abs() < 0.01;
            assert!(straight, "斜めに進む: {path:?}");
            for &wall in walls {
                assert!(!crosses(a, b, wall), "札を通る: {path:?}");
            }
        }
    }

    #[test]
    fn a_square_route_turns_only_as_often_as_it_must() {
        let (left, right) = (card(0., 0.), card(500., 0.));
        let path = square(left, right, None, &[left, right], &[]);
        assert_eq!(path, [Spot::new(213., 75.), Spot::new(487., 75.)]);

        let below = card(500., 400.);
        let path = square(left, below, None, &[left, below], &[]);
        assert_eq!(path.len(), 3, "曲がるのは1回: {path:?}");
        check(&path, &[left, below]);
    }

    #[test]
    fn a_square_route_goes_around_other_cards() {
        let walls = [card(0., 0.), card(600., 0.), card(300., -20.)];
        let path = square(walls[0], walls[1], None, &walls, &[]);
        check(&path, &walls);
        for step in 0..24 {
            let angle = step as f32 * std::f32::consts::TAU / 24.;
            let other = card(angle.cos() * 420., angle.sin() * 420.);
            let walls = [walls[0], other];
            check(&square(walls[0], other, None, &walls, &[]), &walls);
        }
    }

    #[test]
    fn a_route_can_start_from_a_chosen_side_and_end_at_the_pointer() {
        let from = card(0., 0.);
        let at = Spot::new(-300., 60.);
        let pointer = Extent { min: at, max: at };
        for path in [
            square(from, pointer, Some(Side::Right), &[from], &[]),
            flowing(from, pointer, Some(Side::Right), &[from]),
        ] {
            assert_eq!(path[0], Side::Right.port(from));
            assert_eq!(*path.last().unwrap(), at);
        }
    }

    #[test]
    fn a_flowing_route_avoids_hiding_behind_other_cards() {
        let (from, to, between) = (card(0., 0.), card(700., 0.), card(350., 20.));
        let hidden = |path: &[Spot]| {
            let behind = path.iter().filter(|&&spot| crosses(spot, spot, between));
            behind.count()
        };
        let through = hidden(&flowing(from, to, None, &[]));
        let around = hidden(&flowing(from, to, None, &[from, to, between]));
        assert!(around * 3 < through, "{around} / {through}");
    }

    #[test]
    fn a_path_can_be_walked_part_of_the_way() {
        let path = [
            Spot::new(0., 0.),
            Spot::new(100., 0.),
            Spot::new(100., 100.),
        ];
        assert_eq!(walked(&path, 0.5).last(), Some(&Spot::new(100., 0.)));
        assert_eq!(walked(&path, 0.75).last(), Some(&Spot::new(100., 50.)));
        assert_eq!(walked(&path, 1.), path);
    }
}
