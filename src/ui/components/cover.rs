//! 縦長のカバー画像と、それを並べるときのタイル。

use std::path::{Path, PathBuf};

use gpui::{
    AnimationExt as _, AnyElement, App, Bounds, Div, ElementId, FontWeight,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Pixels, Point, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window,
    canvas, div, fill, img, point, prelude::FluentBuilder as _, px, size,
};

use super::motion::glide;
use super::survey::paint_brackets;
use super::tilt::Tilt;
use super::{Anchor, PAGE_GAP, PAGE_TOP, TestId as _, h_flex, v_flex};
use crate::ui::theme::{TextRamp as _, theme};
use crate::ui::{PAGE_MARGIN, page_left};

/// カバーの周りの余白。影と、浮いたときの分。
pub const TILE_PADDING: f32 = 12.;
/// 一番上の行の位置。
pub const LIST_TOP: f32 = PAGE_TOP + PAGE_GAP - TILE_PADDING;
pub const TILE_GAP: f32 = 2.;
/// 広い画面では1枚も大きくして、小さなカバーで埋め尽くさない。
const MIN_WIDTH: (f32, f32) = (180., 236.);
const CAPTION_HEIGHT: f32 = 50.;

/// カバー画像。親の大きさいっぱいに広がる。画像がなければ、`title` を代わりに見せる。
pub fn cover(path: Option<&Path>, title: Option<&str>, radius: f32, cx: &App) -> Div {
    let theme = theme(cx);
    // 画像を読み込んでいる間も、場所が分かるように下地を塗る。
    let frame = h_flex()
        .size_full()
        .justify_center()
        .rounded(px(radius))
        .bg(theme.page.blend(theme.control_hover));
    match path {
        Some(path) => frame.child(
            img(path.to_owned())
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(px(radius)),
        ),
        None => frame
            .p_3()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_secondary)
            .text_center()
            .children(title.map(|title| div().line_clamp(4).child(title.to_owned()))),
    }
}

/// 1枚の大きさ。ウィンドウの幅に合わせて、右端に半端な余白が残らないようにする。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub columns: usize,
    pub width: f32,
    pub cover_height: f32,
}

impl Tile {
    pub fn fit(window: &Window) -> Tile {
        Tile::for_width(window.viewport_size().width.as_f32() - page_left(window))
    }

    fn for_width(page_width: f32) -> Tile {
        let available = page_width - (PAGE_MARGIN - TILE_PADDING) * 2.;
        let least = (page_width * 0.1).clamp(MIN_WIDTH.0, MIN_WIDTH.1);
        let columns = (((available + TILE_GAP) / (least + TILE_GAP)) as usize).max(1);
        let width = (available + TILE_GAP) / columns as f32 - TILE_GAP;
        let width = width.floor().max(64.);
        Tile {
            columns,
            width,
            // SteamやAniListのカバーに近い2:3。
            cover_height: ((width - TILE_PADDING * 2.) * 1.5).floor(),
        }
    }

    fn height(&self) -> f32 {
        self.cover_height + CAPTION_HEIGHT + TILE_PADDING * 2.
    }

    pub fn row_height(&self) -> f32 {
        self.height() + TILE_GAP
    }

    /// 横に1行並べる枠。
    pub fn row(&self) -> Div {
        div()
            .flex()
            .gap(px(TILE_GAP))
            .px(px(PAGE_MARGIN - TILE_PADDING))
            .h(px(self.row_height()))
    }

    /// 一覧の中での、`ix` 番目の左上。
    pub fn place(&self, ix: usize) -> Point<f32> {
        point(
            (ix % self.columns) as f32 * (self.width + TILE_GAP),
            (ix / self.columns) as f32 * self.row_height(),
        )
    }

    /// 一覧の左上から見た位置に、何番目のものがあるか。
    pub fn slot_at(&self, x: f32, y: f32) -> usize {
        let column = (x - (PAGE_MARGIN - TILE_PADDING)) / (self.width + TILE_GAP);
        let row = ((y - LIST_TOP) / self.row_height()).max(0.) as usize;
        row * self.columns + (column.max(0.) as usize).min(self.columns - 1)
    }
}

/// `area` の中でのマウスの位置。左上が0、右下が1。
pub fn pointer_in(area: Bounds<Pixels>, at: Point<Pixels>) -> Point<f32> {
    point(
        ((at.x - area.left()) / area.size.width).clamp(0., 1.),
        ((at.y - area.top()) / area.size.height).clamp(0., 1.),
    )
}

/// 乗せたカバーに照準を合わせる動き。四隅の線が外へ開き、明るい線が上から下へ通る。
fn aim(id: (&'static str, u64), on: bool, cx: &App) -> impl IntoElement + use<> {
    let (ink, accent) = (theme(cx).mark, theme(cx).accent);
    let goal = if on { 1. } else { 0. };
    let paint = move |area: Bounds<Pixels>, amount: f32, window: &mut Window| {
        paint_brackets(area, 1. + 5. * amount, 8. + 14. * amount, ink, window);
        let base = size(area.size.width * amount, px(4.));
        let foot = Bounds::new(point(area.left(), area.bottom() - px(4.)), base);
        window.paint_quad(fill(foot, accent));
        if on && amount < 0.98 {
            let at = point(area.left(), area.top() + area.size.height * amount);
            let line = Bounds::new(at, size(area.size.width, px(2.)));
            window.paint_quad(fill(line, accent.opacity(1. - amount * 0.5)));
        }
    };
    let id = ElementId::from(SharedString::from(format!("aim-{}-{}", id.0, id.1)));
    let spring = glide(cx).with_epsilon(0.005).to(goal);
    div()
        .absolute()
        .inset_0()
        .with_spring(id, spring, move |this, amount| match amount > 0.01 {
            true => this.child(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| paint(area, amount.min(1.), window),
                )
                .size_full(),
            ),
            false => this,
        })
}

/// 一覧の1枚。カバーと、題名と、その下の1行。押したときの動作は、置く側が付ける。
pub struct CoverTile {
    /// 種類の名前とidで見分ける。
    pub kind: &'static str,
    pub id: i64,
    pub title: SharedString,
    pub path: Option<PathBuf>,
    pub tile: Tile,
    /// マウスが乗っている間の、カバーの中での位置。
    pub pointer: Option<Point<f32>>,
    /// カバーの場所を覚えるもの。
    pub place: Anchor,
    /// カバーを描かずに、場所だけを空けておく。
    pub vacant: bool,
    pub focused: bool,
    /// カバーの左上に重ねる言葉。
    pub badge: Option<SharedString>,
    pub caption: AnyElement,
}

impl CoverTile {
    pub fn render(self, cx: &App) -> Stateful<Div> {
        let CoverTile {
            kind,
            id,
            title,
            path,
            tile,
            pointer,
            place,
            vacant,
            focused,
            badge,
            caption,
        } = self;
        let theme = theme(cx);
        let effects = !cx.reduce_motion();
        let radius = theme.radius.cover;
        let (flat, pressed) = (theme.control, theme.control_hover);
        let picture = cover(path.as_deref(), Some(&title), radius, cx);
        let picture = match effects {
            true if theme.scans() => div()
                .relative()
                .size_full()
                .shadow(theme.shadow(14.))
                .child(picture)
                .child(aim((kind, id as u64), pointer.is_some(), cx))
                .into_any_element(),
            true => Tilt {
                id,
                path,
                radius,
                pointer,
                flat: picture.into_any_element(),
            }
            .into_any_element(),
            false => picture.shadow(theme.shadow(14.)).into_any_element(),
        };
        let badge = badge.map(|text| {
            div()
                .caption()
                .font_weight(FontWeight::BOLD)
                .absolute()
                .top_2()
                .left_2()
                .px_2()
                .py(px(2.))
                .rounded(px(theme.radius.pill))
                .bg(theme.accent)
                .text_color(theme.accent_ink)
                .child(text)
        });
        v_flex()
            .id((kind, id as u64))
            .test_id(format!("{kind}-{id}"))
            .role(Role::ListItem)
            .aria_label(title.clone())
            .w(px(tile.width))
            .h(px(tile.height()))
            .p(px(TILE_PADDING))
            .rounded(px(theme.radius.card))
            .cursor_pointer()
            .map(|this| match effects {
                true => this,
                // 浮き上がらせないときは、ほかの一覧と同じように面の色で返事をする。
                false => this
                    .hover(move |style| style.bg(flat))
                    .active(move |style| style.bg(pressed)),
            })
            .when(focused, |this| this.shadow(theme.focus_ring()))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(tile.cover_height))
                    .flex_shrink_0()
                    .child(place.marker())
                    .when(!vacant, |this| this.child(picture).children(badge)),
            )
            .child(
                div()
                    .mt(px(10.))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                h_flex()
                    .caption()
                    .mt(px(2.))
                    .gap(px(5.))
                    .whitespace_nowrap()
                    .text_color(theme.text_secondary)
                    .child(caption),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_window() {
        assert_eq!(Tile::for_width(1240.).columns, 6);
        assert_eq!(Tile::for_width(748.).columns, 3);
        assert_eq!(Tile::for_width(100.).columns, 1);
        for width in 300..3000 {
            let tile = Tile::for_width(width as f32);
            let used = tile.columns as f32 * (tile.width + TILE_GAP) - TILE_GAP;
            let available = width as f32 - (PAGE_MARGIN - TILE_PADDING) * 2.;
            assert!((0. ..=tile.columns as f32).contains(&(available - used)));
        }
    }

    #[test]
    fn an_item_can_be_found_at_its_place() {
        let tile = Tile::for_width(1240.);
        for ix in [0, 3, 5, 6, 14] {
            let place = tile.place(ix);
            let (x, y) = (place.x + PAGE_MARGIN + 40., place.y + LIST_TOP + 60.);
            assert_eq!(tile.slot_at(x, y), ix);
        }
        assert_eq!(tile.slot_at(-50., -50.), 0);
        assert_eq!(tile.slot_at(9999., 0.), 5, "右端の外は、その行の最後");
    }
}
