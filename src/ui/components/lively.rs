//! 押したときに、アイコンが意味に合わせて動く演出。

use std::f32::consts::PI;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, IntoElement, Svg, Transformation, point, px,
    radians, size,
};

use crate::ui::icon::Icon;

#[derive(Clone, Copy)]
enum Effect {
    /// 1回転して少し行き過ぎ、ばねで戻る。
    Spin,
    /// 左右に傾いて揺れる。
    Wiggle,
    /// その向きへ弾む。
    Nudge(f32, f32),
    /// ふくらんで弾む。
    Pop,
}

impl Effect {
    fn of(icon: Icon) -> Effect {
        match icon {
            Icon::Settings | Icon::SettingsFilled | Icon::ArrowSync | Icon::Add => Effect::Spin,
            Icon::Games | Icon::GamesFilled | Icon::Movies | Icon::Edit | Icon::Delete => {
                Effect::Wiggle
            }
            Icon::ArrowDownload | Icon::ChevronDown => Effect::Nudge(0., 1.),
            Icon::ArrowLeft | Icon::ChevronLeft => Effect::Nudge(-1., 0.),
            Icon::Play | Icon::ChevronRight => Effect::Nudge(1., 0.),
            _ => Effect::Pop,
        }
    }

    fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Effect::Spin => 1100,
            Effect::Wiggle => 700,
            Effect::Nudge(..) | Effect::Pop => 550,
        })
    }

    /// `t` は0から1。終わりには、必ず元の見た目に戻る。
    fn at(self, t: f32) -> Transformation {
        let swing = |times: f32| (-5. * t).exp() * (times * PI * t).sin() * (1. - t);
        match self {
            Effect::Spin => Transformation::rotate(radians(spring(t) * 2. * PI)),
            Effect::Wiggle => Transformation::rotate(radians(0.42 * swing(6.))),
            Effect::Nudge(x, y) => {
                let distance = 9. * swing(3.);
                Transformation::translate(point(px(x * distance), px(y * distance)))
            }
            Effect::Pop => {
                let scale = 1. + 0.5 * swing(3.);
                Transformation::scale(size(scale, scale))
            }
        }
    }
}

/// 0から1へ向かい、行き過ぎてから落ち着く。
fn spring(t: f32) -> f32 {
    const DECAY: f32 = 7.;
    const SWING: f32 = 9.5;
    if t >= 1. {
        return 1.;
    }
    1. - (-DECAY * t).exp() * ((SWING * t).cos() + DECAY / SWING * (SWING * t).sin())
}

/// `plays` は押した回数。増えるたびに動く。
pub fn lively(glyph: Svg, icon: Icon, plays: usize, cx: &App) -> AnyElement {
    if plays == 0 || cx.reduce_motion() {
        return glyph.into_any_element();
    }
    let effect = Effect::of(icon);
    glyph
        .with_animation(
            ("lively", plays),
            Animation::new(effect.duration()),
            move |this, t| this.with_transformation(effect.at(t)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spin_goes_past_the_end_and_comes_back() {
        assert!(spring(0.).abs() < 0.001);
        let highest = (0..100)
            .map(|ix| spring(ix as f32 / 100.))
            .fold(0., f32::max);
        assert!((1.05..1.2).contains(&highest), "{highest}");
        assert!((spring(0.999) - 1.).abs() < 0.002);
        assert_eq!(spring(1.), 1.);
    }
}
