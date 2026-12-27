//! 項目を並べて比べられる表。見出しを押すと並べ替わる。

use std::ops::Range;

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, Window,
    div, point, prelude::FluentBuilder as _, px,
};

use super::reorder::Shape;
use super::{GamesPage, cover, sort_icon, status_glyph};
use crate::domain::{Game, SortKey, Stars, format_date, format_duration};
use crate::ui::components::{TestId as _, h_flex, stars};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};
use crate::ui::{PAGE_MARGIN, page_left};

pub(super) const ROW_HEIGHT: f32 = 62.;
/// カードの縁から、行に付く色までの余白。
const INSET: f32 = 8.;
/// カバーとタイトルに、少なくとも残す幅。
const MIN_TITLE: f32 = 260.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Title,
    Status,
    Achievements,
    PlayTime,
    LastPlayed,
    Rating,
}

impl Column {
    /// 狭いときは、詳細で確かめられる項目から省く。
    fn visible(window: &Window) -> Vec<Column> {
        let page = window.viewport_size().width.as_f32() - page_left(window);
        Column::fitting(page - (PAGE_MARGIN + INSET + 4.) * 2.)
    }

    fn fitting(width: f32) -> Vec<Column> {
        const ALL: [Column; 6] = [
            Column::Title,
            Column::Status,
            Column::Achievements,
            Column::PlayTime,
            Column::LastPlayed,
            Column::Rating,
        ];
        /// 先に省く順。
        const SPARE: [Column; 4] = [
            Column::Rating,
            Column::Achievements,
            Column::LastPlayed,
            Column::Status,
        ];
        let mut columns = ALL.to_vec();
        let used = |columns: &[Column]| columns.iter().map(|column| column.width()).sum::<f32>();
        for spare in SPARE {
            if width - used(&columns) >= MIN_TITLE {
                break;
            }
            columns.retain(|&column| column != spare);
        }
        columns
    }

    /// タイトルのほかの列の幅。中の文字がいちばん長いときに合わせる。
    fn width(self) -> f32 {
        match self {
            Column::Title => 0.,
            Column::Status => 132.,
            Column::Achievements => 104.,
            Column::PlayTime => 120.,
            Column::LastPlayed => 148.,
            Column::Rating => 108.,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Column::Title => "タイトル",
            Column::Status => "ステータス",
            Column::Achievements => "実績",
            Column::PlayTime => "プレイ時間",
            Column::LastPlayed => "最後に遊んだ日",
            Column::Rating => "評価",
        }
    }

    fn sort(self) -> Option<SortKey> {
        match self {
            Column::Title => Some(SortKey::Title),
            Column::Status => None,
            Column::Achievements => Some(SortKey::Achievements),
            Column::PlayTime => Some(SortKey::PlayTime),
            Column::LastPlayed => Some(SortKey::RecentlyPlayed),
            Column::Rating => Some(SortKey::Rating),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Column::Title => Icon::Games,
            Column::LastPlayed => Icon::Calendar,
            Column::Status => Icon::Flag,
            _ => self.sort().map_or(Icon::List, sort_icon),
        }
    }

    /// 見出しと中身の幅を揃える。
    fn cell(self) -> Div {
        let cell = h_flex().px_2();
        match self {
            Column::Title => cell.flex_1().min_w_0(),
            _ => cell.flex_shrink_0().w(px(self.width())),
        }
    }
}

impl GamesPage {
    pub(super) fn render_table_header(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        h_flex()
            .flex_shrink_0()
            .h(px(44.))
            .px(px(INSET + 4.))
            .border_b_1()
            .border_color(theme.divider)
            .caption()
            .text_color(theme.text_secondary)
            .children(Column::visible(window).into_iter().map(|column| {
                let active = column.sort() == Some(self.sort);
                // 上向きは、小さい順や五十音順。
                let ascending = (column == Column::Title) != self.reversed;
                let arrow = match ascending {
                    true => Icon::ChevronUp,
                    false => Icon::ChevronDown,
                };
                let hover = theme.control;
                let ring = theme.focus_ring();
                column
                    .cell()
                    .id(column.label())
                    .test_id(format!("column-{}", column.label()))
                    .role(Role::ColumnHeader)
                    .h(px(28.))
                    .gap_1()
                    .rounded(px(theme.radius.control))
                    .child(icon(column.icon(), 14.).text_color(match active {
                        true => theme.text,
                        false => theme.text_secondary,
                    }))
                    .child(column.label())
                    .when(active, |this| {
                        this.text_color(theme.text)
                            .child(icon(arrow, 12.).text_color(theme.text))
                    })
                    .when_some(column.sort(), |this, sort| {
                        this.tab_index(0)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover))
                            .focus_visible(move |style| style.shadow(ring))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sort_by(sort, active && !this.reversed, cx);
                            }))
                    })
            }))
    }

    pub(super) fn render_rows(
        &self,
        range: Range<usize>,
        visible: &[usize],
        cursor: Option<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let columns = Column::visible(window);
        let library = self.library.read(cx);
        range
            .filter_map(|ix| {
                let game = library.games().get(visible[ix])?;
                let running = library.is_running(game.id);
                let row = self.render_row(game, &columns, running, cursor == Some(ix), cx);
                let place = point(0., ix as f32 * ROW_HEIGHT);
                let row = self.slide(div().child(row), game.id, place, cx);
                Some(self.wave.apply(row, game.id, ix, cx))
            })
            .collect()
    }

    fn render_row(
        &self,
        game: &Game,
        columns: &[Column],
        running: bool,
        focused: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = game.id;
        let theme = theme(cx);
        let (hover, pressed) = (theme.control, theme.control_hover);
        let landing = self.landing_place(id);
        let is_landing = landing.is_some();
        let place = landing.unwrap_or_default();
        let source = place.clone();
        let row = h_flex()
            .id(("game", id as u64))
            .test_id(format!("game-{id}"))
            .role(Role::ListItem)
            .aria_label(game.title.clone())
            .cursor_pointer()
            .h_full()
            .px(px(4.))
            .rounded(px(theme.radius.control))
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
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
            .children(columns.iter().map(|&column| {
                let cell = column.cell();
                match column {
                    Column::Title => cell
                        .gap_3()
                        .child(
                            div()
                                .relative()
                                .flex_shrink_0()
                                .w(px(32.))
                                .h(px(48.))
                                .child(place.marker())
                                .when(!is_landing, |this| {
                                    this.child(cover(game, theme.radius.small.min(6.), false, cx))
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(game.title.clone()),
                        ),
                    Column::Status => cell
                        .gap(px(7.))
                        .child(status_glyph(game.status, 16., cx))
                        .child(match running {
                            true => "記録中",
                            false => game.status.label(),
                        }),
                    Column::Achievements => cell.child(match game.achievements {
                        Some(found) => format!("{} / {}", found.unlocked, found.total),
                        None => "-".to_owned(),
                    }),
                    Column::PlayTime => cell.child(match game.total_seconds {
                        0 => "-".to_owned(),
                        seconds => format_duration(seconds),
                    }),
                    Column::LastPlayed => {
                        cell.child(game.last_played.map_or("-".to_owned(), format_date))
                    }
                    Column::Rating if game.rating == Stars::default() => cell.child("-"),
                    Column::Rating => cell.child(stars(game.rating, 14., cx)),
                }
            }))
            .when(self.is_dragged(id), |this| this.opacity(0.25));
        // リストの行は高さが揃っている必要があるので、余白は外側の要素に持たせる。
        div()
            .h(px(ROW_HEIGHT))
            .px(px(INSET))
            .py(px(1.))
            .child(self.draggable(row, game, Shape::Row, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_always_has_room() {
        for width in 570..2400 {
            let columns = Column::fitting(width as f32);
            let used: f32 = columns.iter().map(|column| column.width()).sum();
            assert!(width as f32 - used >= MIN_TITLE, "{width}");
            assert!(columns.contains(&Column::PlayTime));
        }
        assert_eq!(Column::fitting(900.).len(), 6);
    }
}
