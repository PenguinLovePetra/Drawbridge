//! つかんで動かす並べ替え。動かしている間から、隣のゲームが滑って場所を空ける。

use std::time::{Duration, Instant};

use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Context, CursorStyle, Div, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point, Render, Styled as _,
    Window, div, px,
};

use super::{GamesPage, cover, table};
use crate::domain::{Game, ListView, SortKey, merge_order, visible_games};
use crate::ui::components::layers::show_toast;
use crate::ui::components::motion::glide;
use crate::ui::components::{PAGE_TOP, Severity, TILE_PADDING, Tile, Toast, h_flex, surface};
use crate::ui::theme::theme;

/// 一覧の端へ近づけたときに、スクロールが始まる幅と、一番速いときの1秒あたりの量。
const EDGE: f32 = 84.;
const EDGE_SPEED: f32 = 1100.;

/// つかんでいるもの。ほかのドラッグと区別するための型でもある。
#[derive(Clone, Copy)]
pub(super) struct Dragged;

pub(super) struct Reorder {
    /// つかんでいるゲーム。
    id: i64,
    /// 見えているゲームの、始めの順番と、いまの順番。
    start: Vec<i64>,
    order: Vec<i64>,
    updated_at: Instant,
}

impl Reorder {
    pub fn positions(&self, games: &[Game]) -> Vec<usize> {
        self.order
            .iter()
            .filter_map(|id| games.iter().position(|game| game.id == *id))
            .collect()
    }

    fn move_to(&mut self, ix: usize) {
        self.order.retain(|&id| id != self.id);
        self.order.insert(ix.min(self.order.len()), self.id);
    }
}

impl GamesPage {
    pub(super) fn is_dragged(&self, id: i64) -> bool {
        self.reorder
            .as_ref()
            .is_some_and(|reorder| reorder.id == id)
    }

    fn start_reorder(&mut self, id: i64, cx: &mut Context<Self>) {
        let games = self.library.read(cx).games();
        let order: Vec<i64> = self
            .visible(cx)
            .into_iter()
            .map(|ix| games[ix].id)
            .collect();
        self.hovered = None;
        self.peek.close();
        self.reorder = Some(Reorder {
            id,
            start: order.clone(),
            order,
            updated_at: Instant::now(),
        });
        cx.notify();
    }

    /// 描く直前に呼ぶ。マウスの位置に合わせて並びを変え、放されていたら保存する。
    pub(super) fn advance_reorder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reorder.is_none() {
            return;
        }
        if !cx.has_active_drag() {
            return self.finish_reorder(cx);
        }
        let pointer = window.mouse_position();
        self.scroll_at_the_edge(pointer.y, window);
        let area = self.scroll.handle().bounds();
        let x = (pointer.x - area.left()).as_f32();
        let y = (pointer.y - area.top()).as_f32() + self.scroll.scrolled();
        let ix = match self.mode {
            ListView::Grid => Tile::fit(window).slot_at(x, y),
            ListView::Table => (y / table::ROW_HEIGHT).max(0.) as usize,
        };
        if let Some(reorder) = &mut self.reorder {
            reorder.move_to(ix);
        }
    }

    fn scroll_at_the_edge(&mut self, pointer: Pixels, window: &Window) {
        let Some(reorder) = &mut self.reorder else {
            return;
        };
        let now = Instant::now();
        let elapsed = now.duration_since(reorder.updated_at).as_secs_f32();
        reorder.updated_at = now;
        let area = self.scroll.handle().bounds();
        let top = area.top().max(px(PAGE_TOP)).as_f32() + EDGE;
        let bottom = area.bottom().as_f32() - EDGE;
        let pointer = pointer.as_f32();
        let depth = (pointer - bottom).max(0.) - (top - pointer).max(0.);
        let speed = (depth / EDGE).clamp(-1., 1.) * EDGE_SPEED;
        let max = self.scroll.handle().max_offset().y.as_f32();
        let scrolled = self.scroll.scrolled();
        // しばらく動かしていなかった後に、飛ばないようにする。
        let next = (scrolled + speed * elapsed.min(0.05)).clamp(0., max);
        if depth != 0. {
            self.scroll.jump_to(next);
            if next != scrolled || elapsed == 0. {
                window.request_animation_frame();
            }
        }
    }

    fn finish_reorder(&mut self, cx: &mut Context<Self>) {
        let Some(reorder) = self.reorder.take() else {
            return;
        };
        self.settling = Some(Instant::now() + Duration::from_millis(700));
        if reorder.order == reorder.start {
            return;
        }
        let (sort, reversed) = (self.sort, self.reversed);
        let games = self.library.read(cx).games();
        let before: Vec<(i64, i64)> = games.iter().map(|game| (game.id, game.position)).collect();
        // 絞り込んでいるときも、見えていないゲームは、いまの並び順での場所に残す。
        let all: Vec<i64> = visible_games(games, None, "", sort, reversed)
            .into_iter()
            .map(|ix| games[ix].id)
            .collect();
        let order: Vec<(i64, i64)> = merge_order(&all, &reorder.order)
            .into_iter()
            .zip(1..)
            .collect();
        let library = self.library.clone();
        // 描画の途中なので、保存と、ほかの画面への知らせは後に回す。
        self.sort = SortKey::Manual;
        self.reversed = false;
        let page = cx.entity();
        cx.defer(move |cx| {
            let saved = library.update(cx, |library, cx| library.arrange(&order, cx));
            page.update(cx, |page, cx| match saved {
                true => page.set_sort(SortKey::Manual, false, cx),
                false => page.set_sort(sort, reversed, cx),
            });
            if saved && sort != SortKey::Manual {
                let undo = move |_: &mut Window, cx: &mut App| {
                    library.update(cx, |library, cx| library.arrange(&before, cx));
                    page.update(cx, |page, cx| page.sort_by(sort, reversed, cx));
                };
                show_toast(
                    Toast::new(Severity::Info, "並び順を変えました").action("元に戻す", undo),
                    cx,
                );
            }
        });
    }

    /// 並びが変わったとき、前の場所から滑らせる。`at` は、一覧の中での新しい場所。
    pub(super) fn slide(&self, element: Div, id: i64, at: Point<f32>, cx: &App) -> Div {
        let settling = self.settling.is_some_and(|until| Instant::now() < until);
        if self.reorder.is_none() && !settling {
            return element;
        }
        let across = element.with_spring(
            ("slide-x", id as u64),
            glide(cx).to(at.x),
            move |this, x| this.left(px(x - at.x)),
        );
        div().child(div().child(across).with_spring(
            ("slide-y", id as u64),
            glide(cx).to(at.y),
            move |this, y| this.top(px(y - at.y)),
        ))
    }

    /// ゲームをつかめるようにする。
    pub(super) fn draggable<E: gpui::StatefulInteractiveElement>(
        &self,
        element: E,
        game: &Game,
        shape: Shape,
        cx: &Context<Self>,
    ) -> E {
        let (page, game) = (cx.weak_entity(), game.clone());
        element.on_drag(Dragged, move |_, grabbed, window, cx| {
            page.update(cx, |page, cx| page.start_reorder(game.id, cx))
                .ok();
            // つかんだ直後は、まだドラッグが始まったことになっていない。
            window.defer(cx, |window, cx| {
                cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
            });
            preview(&game, shape, grabbed, cx)
        })
    }
}

/// マウスに付いてくる絵の形。
#[derive(Clone, Copy)]
pub(super) enum Shape {
    Cover { width: f32, height: f32 },
    Row,
}

struct Preview {
    game: Game,
    shape: Shape,
    grabbed: Point<Pixels>,
}

fn preview(game: &Game, shape: Shape, grabbed: Point<Pixels>, cx: &mut App) -> Entity<Preview> {
    let game = game.clone();
    cx.new(|_| Preview {
        game,
        shape,
        grabbed,
    })
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let element: AnyElement = match self.shape {
            Shape::Cover { width, height } => div()
                .p(px(TILE_PADDING))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .rounded(px(theme.radius.cover))
                        .shadow(theme.shadow(40.))
                        .child(cover(&self.game, theme.radius.cover, true, cx)),
                )
                .into_any_element(),
            // 行は長いので、つかんだ場所の近くにだけ見せる。
            Shape::Row => div()
                .pl((self.grabbed.x - px(28.)).max(px(0.)))
                .child(
                    surface(theme.flyout, theme.radius.control, 32., cx).child(
                        h_flex()
                            .h(px(table::ROW_HEIGHT - 2.))
                            .w(px(300.))
                            .px(px(8.))
                            .gap_3()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(32.))
                                    .h(px(48.))
                                    .child(cover(&self.game, 6., false, cx)),
                            )
                            .child(div().min_w_0().truncate().child(self.game.title.clone())),
                    ),
                )
                .into_any_element(),
        };
        div()
            .id("dragged-game")
            .font(theme.font.clone())
            .text_color(theme.text)
            .child(element)
    }
}
