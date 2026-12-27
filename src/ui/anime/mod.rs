//! アニメのページ。棚に並べて、どこまで見たかと、感想を残す。

mod add;
mod detail;
mod history_import;

pub use add::open_add_anime;
pub use history_import::open_history_import;

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Bounds, Context, Entity, ExternalPaths,
    Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    NavigationDirection, ParentElement as _, Pixels, Point, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Svg, UniformListScrollHandle,
    Window, div, point, prelude::FluentBuilder as _, px, size, uniform_list,
};

use super::PAGE_MARGIN;
use super::activity::{ActivityView, Shelf};
use super::board::Stage;
use super::components::layers::{confirm, open_menu};
use super::components::motion::entrance;
use super::components::{
    Anchor, Button, ButtonKind, CoverTile, LIST_TOP, Mark, MenuItem, PAGE_TOP, Peek, Scroll,
    Summary, TILE_PADDING, Tile, h_flex, page_header, pointer_in, scrollbar, surface, title_menu,
    v_flex,
};
use super::icon::{Icon, icon};
use super::theme::{TextRamp as _, theme};
use crate::app::Library;
use crate::domain::{Anime, Subject, WatchStatus, format_date, visible_anime};
use detail::AnimeDetail;

pub struct AnimePage {
    library: Entity<Library>,
    /// 絞り込んでいるステータス。
    status: Option<WatchStatus>,
    detail: Option<Entity<AnimeDetail>>,
    /// 詳細の上に広げたボード。
    stage: Entity<Stage>,
    activity: Option<Entity<ActivityView>>,
    list: UniformListScrollHandle,
    scroll: Scroll,
    hovered: Option<i64>,
    /// そのカバーの中での、マウスの位置。
    pointer: Point<f32>,
    peek: Peek,
    /// 横に詳しく出しているアニメと、その最後のメモ。
    peeked: Option<(i64, Option<SharedString>)>,
    _subscriptions: Vec<Subscription>,
}

impl AnimePage {
    pub fn new(library: Entity<Library>, cx: &mut Context<Self>) -> AnimePage {
        let stage = cx.new(|_| Stage::new(library.clone()));
        let changed = cx.observe(&library, |this, library, cx| {
            let gone = this.detail.take_if(|detail| {
                let id = detail.read(cx).id();
                library.read(cx).find_anime(id).is_none()
            });
            if gone.is_some() {
                this.stage.update(cx, Stage::clear);
            }
            cx.notify();
        });
        let subscriptions = vec![changed, cx.observe(&stage, |_, _, cx| cx.notify())];
        let list = UniformListScrollHandle::new();
        AnimePage {
            library,
            status: None,
            detail: None,
            stage,
            activity: None,
            scroll: Scroll::of(&list),
            list,
            hovered: None,
            pointer: point(0.5, 0.5),
            peek: Peek::default(),
            peeked: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn open_detail(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = None;
        self.peek.close();
        self.stage.update(cx, Stage::clear);
        let (library, page, stage) = (self.library.clone(), cx.weak_entity(), &self.stage);
        self.detail = Some(cx.new(|cx| AnimeDetail::new(library, page, stage, id, window, cx)));
        cx.notify();
    }

    /// 1つ前の画面へ戻る。
    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.stage.update(cx, Stage::step_back) {
            return;
        }
        if self.detail.take().is_none() {
            self.activity = None;
        }
        cx.notify();
    }

    /// 一覧まで戻る。
    pub fn show_list(&mut self, cx: &mut Context<Self>) {
        (self.detail, self.activity) = (None, None);
        self.stage.update(cx, Stage::clear);
        cx.notify();
    }

    fn open_activity(&mut self, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let (page, back) = (cx.weak_entity(), cx.weak_entity());
        let shelf = Shelf {
            title: "視聴記録",
            icon: Icon::Movies,
            read: |library, cx| library.anime_activity(cx),
            find: |library, id| {
                let anime = library.find_anime(id)?;
                Some((anime.title.clone().into(), anime.cover_path.clone()))
            },
            open: Rc::new(move |id, _, window, cx| {
                page.update(cx, |page, cx| page.open_detail(id, window, cx))
                    .ok();
            }),
            back: Rc::new(move |_, cx| {
                back.update(cx, |page, cx| page.go_back(cx)).ok();
            }),
        };
        self.activity = Some(cx.new(|cx| ActivityView::new(library, shelf, cx)));
        cx.notify();
    }

    /// `place` はカバーの場所。少し待つと、その横に詳しい内容が出る。
    fn hover(&mut self, id: i64, inside: bool, place: &Anchor, cx: &mut Context<Self>) {
        // 隣へ移ったときは、隣に乗った知らせが先に届くことがある。
        let next = match inside {
            true => Some(id),
            false => self.hovered.filter(|&hovered| hovered != id),
        };
        if self.hovered == next {
            return;
        }
        self.hovered = next;
        match next {
            Some(id) => self.peek.wait(
                place.clone(),
                cx,
                |this| &mut this.peek,
                move |this, cx| {
                    let subject = Subject::Anime(id);
                    let memos = this
                        .library
                        .update(cx, |library, cx| library.memos(subject, cx));
                    let last = memos.and_then(|memos| Some(memos.first()?.text.clone().into()));
                    this.peeked = Some((id, last));
                },
            ),
            None => self.peek.close(),
        }
        cx.notify();
    }

    fn render_peek(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let (id, memo) = self.peeked.as_ref()?;
        let anime = self.library.read(cx).find_anime(*id)?;
        let mut facts = vec![(Icon::PlayCircle, anime.count())];
        if let Some(time) = anime.last_watched {
            facts.push((Icon::Calendar, format_date(time)));
        }
        if !anime.studio.is_empty() {
            facts.push((Icon::Building, anime.studio.clone()));
        }
        let summary = Summary {
            title: anime.title.clone().into(),
            glyph: status_glyph(anime.status, 16., cx),
            status: anime.status.label(),
            rating: anime.rating,
            facts,
            memo: memo.clone(),
        };
        self.peek.render(summary, window, cx)
    }

    fn open_more_menu(&self, anchor: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let import = MenuItem::new("視聴履歴を取り込む")
            .icon(Icon::ArrowDownload)
            .on_click(move |window, cx| open_history_import(library.clone(), None, window, cx));
        open_menu(anchor, vec![import], window, cx);
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let open = move |anchor: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            view.update(cx, |this, cx| this.open_status_menu(anchor, window, cx));
        };
        let title = self.status.map_or("すべてのアニメ", WatchStatus::label);
        let glyph = self.status.map(|status| status_glyph(status, 22., cx));
        let more = Anchor::default();
        let tools = surface(theme(cx).card, theme(cx).radius.control + 4., 16., cx)
            .flex()
            .items_center()
            .flex_shrink_0()
            .p(px(4.))
            .gap(px(2.))
            .child(
                Button::new("anime-add")
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::Add)
                    .label("追加")
                    .on_click(cx.listener(|this, _, window, cx| {
                        open_add_anime(this.library.clone(), window, cx);
                    })),
            )
            .child(
                Button::new("anime-activity")
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::Histogram)
                    .tooltip("視聴記録")
                    .on_click(cx.listener(|this, _, _, cx| this.open_activity(cx))),
            )
            .child(
                div().relative().child(more.marker()).child(
                    Button::new("anime-menu")
                        .kind(ButtonKind::Subtle)
                        .icon(Icon::More)
                        .tooltip("その他")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_more_menu(more.bounds(), window, cx);
                        })),
                ),
            );
        h_flex()
            .w_full()
            .justify_between()
            .gap_4()
            .child(title_menu(title, glyph, open, cx))
            .child(tools)
    }

    fn open_status_menu(
        &self,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anime = self.library.read(cx).anime();
        let choices = std::iter::once(None).chain(WatchStatus::ALL.map(Some));
        let items = choices.map(|status| {
            let shown = anime
                .iter()
                .filter(|anime| status.is_none_or(|status| anime.status == status));
            let view = cx.entity();
            MenuItem::new(status.map_or("すべて", WatchStatus::label))
                .mark(Some(match status {
                    Some(status) => status_mark(status, cx),
                    None => Mark::Icon(Icon::Library, theme(cx).text_secondary),
                }))
                .detail(shown.count().to_string())
                .checked(status == self.status)
                .on_click(move |_, cx| {
                    view.update(cx, |this, cx| {
                        this.status = status;
                        this.scroll.jump_to(0.);
                        cx.notify();
                    });
                })
        });
        open_menu(anchor, items.collect(), window, cx);
    }

    fn open_anime_menu(
        &mut self,
        id: i64,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.peek.close();
        let library = &self.library;
        let Some(anime) = library.read(cx).find_anime(id) else {
            return;
        };
        let mut items = Vec::new();
        if let Some(next) = anime.next_episode() {
            let library = library.clone();
            items.push(
                MenuItem::new(format!("第{next}話を見た"))
                    .icon(Icon::Checkmark)
                    .on_click(move |_, cx| watch(&library, id, next, cx)),
            );
            items.push(MenuItem::separator());
        }
        items.extend(WatchStatus::ALL.map(|status| {
            let library = library.clone();
            MenuItem::new(status.label())
                .mark(Some(status_mark(status, cx)))
                .checked(status == anime.status)
                .on_click(move |_, cx| set_status(&library, id, status, cx))
        }));
        items.push(MenuItem::separator());
        items.push(delete_item(library, id));
        let anchor = Bounds::new(position, size(px(0.), px(0.)));
        open_menu(anchor, items, window, cx);
    }

    fn render_tile(&self, anime: &Anime, tile: Tile, cx: &Context<Self>) -> AnyElement {
        let id = anime.id;
        let place = Anchor::default();
        let (area, beside) = (place.clone(), place.clone());
        let caption = h_flex()
            .flex_1()
            .gap(px(5.))
            .child(status_glyph(anime.status, 14., cx))
            .child(anime.status.label())
            .child(div().flex_1())
            .when(anime.watched > 0, |this| this.child(anime.count()));
        let ring = theme(cx).focus_ring();
        CoverTile {
            kind: "anime",
            id,
            title: anime.title.clone().into(),
            path: anime.cover_path.clone(),
            tile,
            pointer: (self.hovered == Some(id)).then_some(self.pointer),
            place,
            vacant: false,
            focused: false,
            badge: None,
            caption: caption.into_any_element(),
        }
        .render(cx)
        .tab_index(0)
        .focus_visible(move |style| style.shadow(ring))
        .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
            this.hover(id, *inside, &beside, cx);
        }))
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            this.pointer = pointer_in(area.bounds(), event.position);
            cx.notify();
        }))
        .on_click(cx.listener(move |this, _, window, cx| this.open_detail(id, window, cx)))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.open_anime_menu(id, event.position, window, cx);
            }),
        )
        .into_any_element()
    }

    fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let anime = self.library.read(cx).anime();
        let visible = visible_anime(anime, self.status, "");
        if visible.is_empty() {
            let none = anime.is_empty();
            let library = self.library.clone();
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_4()
                .child(match none {
                    true => div().subtitle().child("まだアニメがありません"),
                    false => div()
                        .text_color(theme(cx).text_secondary)
                        .child("このステータスのアニメはありません"),
                })
                .when(none, |this| {
                    this.child(
                        Button::new("welcome-anime")
                            .kind(ButtonKind::Accent)
                            .icon(Icon::Search)
                            .label("アニメを探す")
                            .on_click(move |_, window, cx| {
                                open_add_anime(library.clone(), window, cx);
                            }),
                    )
                })
                .into_any_element();
        }
        let tile = Tile::fit(window);
        let rows = visible.len().div_ceil(tile.columns);
        let list = uniform_list(
            "anime",
            rows,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let anime = this.library.read(cx).anime();
                range
                    .map(|row| {
                        let start = row * tile.columns;
                        let end = (start + tile.columns).min(visible.len());
                        let shown = visible[start.min(end)..end].iter();
                        let tiles = shown
                            .filter_map(|&ix| Some(this.render_tile(anime.get(ix)?, tile, cx)));
                        tile.row().children(tiles).into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .pt(px(LIST_TOP))
        .pb(px(PAGE_MARGIN - TILE_PADDING));
        div()
            .id("anime-list")
            .role(Role::List)
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.peek.close();
                cx.notify();
            }))
            .relative()
            .flex_1()
            .min_h_0()
            .child(list.track_scroll(&self.list).size_full())
            .child(self.scroll.driver())
            .child(scrollbar("anime", &self.scroll).below(PAGE_TOP))
            .into_any_element()
    }
}

impl Render for AnimePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let base = div().id("anime-page").relative().size_full().on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Back),
            cx.listener(|this, _, _, cx| this.go_back(cx)),
        );
        if let Some(detail) = &self.detail {
            let stage = self.stage.read(cx);
            return base
                .children((!stage.covers(cx)).then(|| detail.clone()))
                .children(stage.board());
        }
        if let Some(activity) = &self.activity {
            return base.child(activity.clone());
        }
        let list = v_flex()
            .relative()
            .size_full()
            .child(self.render_list(window, cx))
            .child(page_header(
                self.render_header(cx),
                Some(&self.scroll),
                PAGE_MARGIN,
                cx,
            ));
        let hover = theme(cx).control;
        let library = self.library.clone();
        base.drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(hover))
            .on_drop(move |paths: &ExternalPaths, window, cx| {
                let path = paths.paths().first().cloned();
                open_history_import(library.clone(), path, window, cx);
            })
            .child(list.with_animation("list-in", entrance(260), |this, t| this.opacity(t)))
            .children(self.render_peek(window, cx))
    }
}

fn watch(library: &Entity<Library>, id: i64, watched: u32, cx: &mut App) {
    library.update(cx, |library, cx| library.set_watched(id, watched, cx));
}

fn set_status(library: &Entity<Library>, id: i64, status: WatchStatus, cx: &mut App) {
    library.update(cx, |library, cx| library.set_watch_status(id, status, cx));
}

/// 確かめてから棚から外す、メニューの項目。
fn delete_item(library: &Entity<Library>, id: i64) -> MenuItem {
    let library = library.clone();
    MenuItem::new("削除")
        .icon(Icon::Delete)
        .destructive()
        .on_click(move |window, cx| {
            let Some(anime) = library.read(cx).find_anime(id) else {
                return;
            };
            let question = format!("「{}」を棚から削除しますか？", anime.title);
            let library = library.clone();
            confirm(
                question,
                "見た記録とメモも消え、元に戻せません。",
                "削除",
                window,
                cx,
                move |_, cx| library.update(cx, |library, cx| library.delete_anime(id, cx)),
            );
        })
}

/// ゲームのステータスと、同じ意味には同じ色を使う。
fn status_color(status: WatchStatus, cx: &App) -> Hsla {
    match status {
        WatchStatus::Planned => theme(cx).text_secondary,
        WatchStatus::Watching => gpui::rgb(0x2f7bff).into(),
        WatchStatus::Paused => gpui::rgb(0xf59324).into(),
        WatchStatus::Finished => gpui::rgb(0x1fae78).into(),
    }
}

fn status_icon(status: WatchStatus) -> Icon {
    match status {
        WatchStatus::Planned => Icon::Bookmark,
        WatchStatus::Watching => Icon::PlayCircle,
        WatchStatus::Paused => Icon::PauseCircle,
        WatchStatus::Finished => Icon::CheckmarkCircle,
    }
}

fn status_glyph(status: WatchStatus, size: f32, cx: &App) -> Svg {
    icon(status_icon(status), size).text_color(status_color(status, cx))
}

fn status_mark(status: WatchStatus, cx: &App) -> Mark {
    Mark::Icon(status_icon(status), status_color(status, cx))
}
