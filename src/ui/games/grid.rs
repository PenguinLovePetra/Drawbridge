//! カバー画像を並べた一覧。

use std::ops::Range;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement as _, Role, StatefulInteractiveElement as _,
    Styled as _, Window, div, point, prelude::FluentBuilder as _, px,
};

use super::reorder::Shape;
use super::tilt::Tilt;
use super::{GamesPage, cover, status_glyph};
use crate::domain::{Game, format_hours};
use crate::ui::components::{PAGE_GAP, PAGE_TOP, TestId as _, h_flex, progress_bar, v_flex};
use crate::ui::theme::{TextRamp as _, theme};
use crate::ui::{PAGE_MARGIN, page_left};

/// カバーの周りの余白。影と、浮いたときの分。
pub(super) const PADDING: f32 = 12.;
/// 一番上の行の位置。
pub(super) const LIST_TOP: f32 = PAGE_TOP + PAGE_GAP - PADDING;
const GAP: f32 = 2.;
const MIN_WIDTH: f32 = 180.;
const CAPTION_HEIGHT: f32 = 56.;

/// 1枚の大きさ。ウィンドウの幅に合わせて、右端に半端な余白が残らないようにする。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub columns: usize,
    width: f32,
    cover_height: f32,
}

impl Tile {
    pub fn fit(window: &Window) -> Tile {
        Tile::for_width(window.viewport_size().width.as_f32() - page_left(window))
    }

    fn for_width(page_width: f32) -> Tile {
        let available = page_width - (PAGE_MARGIN - PADDING) * 2.;
        let columns = (((available + GAP) / (MIN_WIDTH + GAP)) as usize).max(1);
        let width = ((available + GAP) / columns as f32 - GAP).floor().max(64.);
        Tile {
            columns,
            width,
            // Steamのカバーと同じ2:3。
            cover_height: ((width - PADDING * 2.) * 1.5).floor(),
        }
    }

    fn height(&self) -> f32 {
        self.cover_height + CAPTION_HEIGHT + PADDING * 2.
    }

    pub fn row_height(&self) -> f32 {
        self.height() + GAP
    }

    /// 一覧の中での、`ix` 番目の左上。
    fn place(&self, ix: usize) -> gpui::Point<f32> {
        point(
            (ix % self.columns) as f32 * (self.width + GAP),
            (ix / self.columns) as f32 * self.row_height(),
        )
    }

    /// 一覧の左上から見た位置に、何番目のゲームがあるか。
    pub fn slot_at(&self, x: f32, y: f32) -> usize {
        let column = ((x - (PAGE_MARGIN - PADDING)) / (self.width + GAP)).max(0.) as usize;
        let row = ((y - LIST_TOP) / self.row_height()).max(0.) as usize;
        row * self.columns + column.min(self.columns - 1)
    }
}

impl GamesPage {
    pub(super) fn render_tiles(
        &self,
        rows: Range<usize>,
        visible: &[usize],
        tile: Tile,
        cursor: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let library = self.library.read(cx);
        rows.map(|row| {
            let start = row * tile.columns;
            let end = (start + tile.columns).min(visible.len());
            div()
                .flex()
                .gap(px(GAP))
                .px(px(PAGE_MARGIN - PADDING))
                .h(px(tile.row_height()))
                .children((start..end).filter_map(|ix| {
                    let game = library.games().get(visible[ix])?;
                    let running = library.is_running(game.id);
                    let element = self.render_tile(game, tile, running, cursor == Some(ix), cx);
                    let element = div().child(element);
                    let element = self.slide(element, game.id, tile.place(ix), cx);
                    Some(self.wave.apply(element, game.id, ix))
                }))
                .into_any_element()
        })
        .collect()
    }

    fn render_tile(
        &self,
        game: &Game,
        tile: Tile,
        running: bool,
        focused: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = game.id;
        let theme = theme(cx);
        let hovered = self.hovered == Some(id);
        let effects = !cx.reduce_motion();
        let radius = theme.radius.cover;
        let landing = self.landing_place(id);
        let is_landing = landing.is_some();
        let place = landing.unwrap_or_default();
        let (source, area) = (place.clone(), place.clone());
        let (flat, pressed) = (theme.control, theme.control_hover);
        let picture = cover(game, radius, true, cx);
        let picture = match effects {
            true => Tilt {
                id,
                path: game.cover_path.clone(),
                radius,
                pointer: hovered.then_some(self.pointer),
                flat: picture.into_any_element(),
            }
            .into_any_element(),
            false => picture.shadow(theme.shadow(14.)).into_any_element(),
        };
        let badge = running.then(|| {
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
                .child("記録中")
        });
        let shape = Shape::Cover {
            width: tile.width - PADDING * 2.,
            height: tile.cover_height,
        };
        let element = v_flex()
            .id(("game", id as u64))
            .test_id(format!("game-{id}"))
            .role(Role::ListItem)
            .aria_label(game.title.clone())
            .w(px(tile.width))
            .h(px(tile.height()))
            .p(px(PADDING))
            .rounded(px(theme.radius.card))
            .cursor_pointer()
            .map(|this| match effects {
                true => this,
                // 浮き上がらせないときは、ほかの一覧と同じように面の色で返事をする。
                false => this
                    .hover(move |style| style.bg(flat))
                    .active(move |style| style.bg(pressed)),
            })
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.hover(id, *inside, cx)))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let (area, at) = (area.bounds(), event.position);
                let pointer = point(
                    ((at.x - area.left()) / area.size.width).clamp(0., 1.),
                    ((at.y - area.top()) / area.size.height).clamp(0., 1.),
                );
                this.point_at(pointer, cx);
            }))
            .when(focused, |this| this.shadow(theme.focus_ring()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_detail(id, Some(source.bounds()), window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.open_game_menu(id, event.position, window, cx);
                }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(tile.cover_height))
                    .flex_shrink_0()
                    .child(place.marker())
                    .when(!is_landing, |this| this.child(picture).children(badge)),
            )
            .child(
                // 進捗のないゲームでも場所を空けておき、題名の位置を揃える。
                div()
                    .h(px(4.))
                    .mt_2()
                    .flex_shrink_0()
                    .when(game.progress > 0, |this| {
                        this.child(progress_bar(game.progress, cx))
                    }),
            )
            .child(
                div()
                    .mt_1()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(game.title.clone()),
            )
            .child(
                h_flex()
                    .caption()
                    .mt(px(2.))
                    .gap(px(5.))
                    .whitespace_nowrap()
                    .text_color(theme.text_secondary)
                    .child(status_glyph(game.status, 14., cx))
                    .child(game.status.label())
                    .child(div().flex_1())
                    .children((game.total_seconds > 0).then(|| format_hours(game.total_seconds))),
            )
            // つかんでいる間は、入る場所だけが分かるようにする。
            .when(self.is_dragged(id), |this| this.opacity(0.25));
        self.draggable(element, game, shape, cx)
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
            let used = tile.columns as f32 * (tile.width + GAP) - GAP;
            let available = width as f32 - (PAGE_MARGIN - PADDING) * 2.;
            assert!((0. ..=tile.columns as f32).contains(&(available - used)));
        }
    }

    #[test]
    fn a_game_can_be_found_at_its_place() {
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
