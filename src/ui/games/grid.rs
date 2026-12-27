//! カバー画像を並べた一覧。

use std::ops::Range;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement as _, StatefulInteractiveElement as _, Styled as _, div,
    prelude::FluentBuilder as _,
};

use super::reorder::Shape;
use super::{GamesPage, status_glyph};
use crate::domain::{Game, format_hours};
use crate::ui::components::{CoverTile, TILE_PADDING, Tile, h_flex, pointer_in};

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
            tile.row()
                .children((start..end).filter_map(|ix| {
                    let game = library.games().get(visible[ix])?;
                    let running = library.is_running(game.id);
                    let element = self.render_tile(game, tile, running, cursor == Some(ix), cx);
                    let element = div().child(element);
                    let element = self.slide(element, game.id, tile.place(ix), cx);
                    Some(self.wave.apply(element, game.id, ix, cx))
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
        let landing = self.landing_place(id);
        let vacant = landing.is_some();
        let place = landing.unwrap_or_default();
        let (source, area, beside) = (place.clone(), place.clone(), place.clone());
        let caption = h_flex()
            .flex_1()
            .gap(gpui::px(5.))
            .child(status_glyph(game.status, 14., cx))
            .child(game.status.label())
            .child(div().flex_1())
            .children((game.total_seconds > 0).then(|| format_hours(game.total_seconds)));
        let element = CoverTile {
            kind: "game",
            id,
            title: game.title.clone().into(),
            path: game.cover_path.clone(),
            tile,
            pointer: (self.hovered == Some(id)).then_some(self.pointer),
            place,
            vacant,
            focused,
            badge: running.then(|| "記録中".into()),
            caption: caption.into_any_element(),
        }
        .render(cx)
        .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
            this.hover(id, *inside, &beside, cx);
        }))
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            this.point_at(pointer_in(area.bounds(), event.position), cx);
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_detail(id, Some(source.bounds()), window, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.open_game_menu(id, event.position, window, cx);
            }),
        )
        // つかんでいる間は、入る場所だけが分かるようにする。
        .when(self.is_dragged(id), |this| this.opacity(0.25));
        let shape = Shape::Cover {
            width: tile.width - TILE_PADDING * 2.,
            height: tile.cover_height,
        };
        self.draggable(element, game, shape, cx)
    }
}
