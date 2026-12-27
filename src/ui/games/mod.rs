//! ゲームのページ。一覧、絞り込み、並べ替え、詳細、ボードを1つにまとめる。

mod board;
mod detail;
mod forms;
mod grid;
mod history;
mod reorder;
mod riot_form;
mod steam_import;
mod table;

pub use forms::open_add_form;
pub use riot_form::open_riot_form;
pub use steam_import::open_steam_import;

use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Bounds, Context, Div, Entity,
    ExternalPaths, FocusHandle, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, NavigationDirection, ParentElement as _, Pixels, Point, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Svg,
    UniformListScrollHandle, Window, deferred, div, point, px, rgb, size, uniform_list,
};

use super::PAGE_MARGIN;
use super::activity::{ActivityView, Shelf};
use super::components;
use super::components::layers::{confirm, open_menu, show_toast};
use super::components::motion::{entrance, rise};
use super::components::{
    Anchor, Button, ButtonKind, LIST_TOP, Mark, MenuItem, PAGE_TOP, Peek, Scroll, Select, Severity,
    Summary, TILE_PADDING, Tile, Toast, card, h_flex, page_header, scrollbar, surface, title_menu,
    v_flex,
};
use super::icon::{Icon, icon};
use super::theme::{TextRamp as _, theme};
use crate::app::Library;
use crate::domain::{
    Game, ListView, SortKey, Status, Subject, format_date, format_duration, visible_games,
};
use board::BoardView;
use detail::DetailView;
use reorder::{Dragged, Reorder};

/// カバーが、一覧と詳細の間を飛ぶ時間（ミリ秒）。
const FLIGHT: u64 = 480;
/// 一覧が順に浮き上がるとき、隣の項目とのずれ（ミリ秒）と、ずらす項目の数。
const WAVE_STEP: u64 = 16;
const WAVE_LIMIT: usize = 24;

/// 一覧の中身が入れ替わったときに、順に浮き上がらせる動き。
/// 後からスクロールで見えた項目まで動かないように、始めの間だけ付ける。
struct Wave {
    number: usize,
    until: Instant,
}

impl Wave {
    fn new(number: usize) -> Wave {
        Wave {
            number,
            until: Instant::now() + Duration::from_millis(900),
        }
    }

    fn apply(&self, element: Div, id: i64, ix: usize) -> AnyElement {
        if Instant::now() > self.until {
            return element.into_any_element();
        }
        let delay = ix.min(WAVE_LIMIT) as u64 * WAVE_STEP;
        let id = SharedString::from(format!("wave-{}-{id}", self.number));
        rise(element, id, delay).into_any_element()
    }
}

/// 詳細から戻るときに、カバーが一覧の元の場所へ収まっていく動き。
struct Landing {
    number: usize,
    id: i64,
    from: Bounds<Pixels>,
    /// 一覧でのカバーの場所。描いてみるまでは分からない。
    to: Anchor,
}

pub struct GamesPage {
    library: Entity<Library>,
    status: Option<Status>,
    sort: SortKey,
    reversed: bool,
    mode: ListView,
    detail: Option<Entity<DetailView>>,
    /// 詳細の上に広げたボード。
    board: Option<Entity<BoardView>>,
    /// 日ごとの記録。ここからゲームの詳細を開いたら、戻る先になる。
    activity: Option<Entity<ActivityView>>,
    landing: Option<Landing>,
    /// これまでに戻った回数。動きを見分けるために数える。
    landings: usize,
    /// ページ全体の場所。
    area: Anchor,
    list: UniformListScrollHandle,
    scroll: Scroll,
    /// つかんで動かしている途中の並び。
    reorder: Option<Reorder>,
    /// 動かし終えた後も、この時刻までは、隣のゲームが滑って収まるのを見せる。
    settling: Option<Instant>,
    list_focus: FocusHandle,
    /// キーボードで選んでいる、一覧の中の位置。
    cursor: usize,
    /// マウスが乗っているゲーム。
    hovered: Option<i64>,
    peek: Peek,
    /// 横に詳しく出しているゲームと、その最後のメモ。
    peeked: Option<(i64, Option<SharedString>)>,
    /// そのゲームのカバーの中での、マウスの位置。左上が0、右下が1。
    pointer: Point<f32>,
    wave: Wave,
    _subscriptions: Vec<Subscription>,
}

impl GamesPage {
    pub fn new(library: Entity<Library>, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![cx.observe(&library, |this, library, cx| {
            let exists = |id| library.read(cx).game(id).is_some();
            if this
                .detail
                .as_ref()
                .is_some_and(|detail| !exists(detail.read(cx).game_id()))
            {
                (this.detail, this.board) = (None, None);
            }
            cx.notify();
        })];
        let settings = library.read(cx).settings();
        let (sort, reversed, mode) = (settings.sort, settings.reversed, settings.view);
        let list = UniformListScrollHandle::new();
        GamesPage {
            library,
            status: None,
            sort,
            reversed,
            mode,
            detail: None,
            board: None,
            activity: None,
            landing: None,
            landings: 0,
            area: Anchor::default(),
            scroll: Scroll::of(&list),
            list,
            reorder: None,
            settling: None,
            list_focus: cx.focus_handle().tab_stop(true),
            cursor: 0,
            hovered: None,
            peek: Peek::default(),
            peeked: None,
            pointer: point(0.5, 0.5),
            wave: Wave::new(0),
            _subscriptions: subscriptions,
        }
    }

    /// `from` は一覧でのカバーの場所。詳細のカバーが、そこから飛んでくる。
    pub fn open_detail(
        &mut self,
        id: i64,
        from: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hovered = None;
        self.peek.close();
        (self.landing, self.board) = (None, None);
        let library = self.library.clone();
        let page = cx.weak_entity();
        self.detail = Some(cx.new(|cx| DetailView::new(library, page, id, from, window, cx)));
        cx.notify();
    }

    #[cfg(test)]
    pub fn detail_id(&self, cx: &App) -> Option<i64> {
        self.detail.as_ref().map(|detail| detail.read(cx).game_id())
    }

    /// `home` は、詳細にある小さな見本の場所。そこから広がり、閉じるとそこへ戻る。
    fn open_board(&mut self, id: i64, home: Anchor, window: &mut Window, cx: &mut Context<Self>) {
        let (library, page) = (self.library.clone(), cx.weak_entity());
        let board = cx.new(|cx| BoardView::new(library, page, id, home, window, cx));
        self.board = Some(board.clone());
        self.after_flight(cx, move |_, cx| {
            board.update(cx, |board, cx| board.settle(cx));
        });
        cx.notify();
    }

    fn close_board(&mut self, cx: &mut Context<Self>) {
        let Some(board) = self.board.clone() else {
            return;
        };
        if cx.reduce_motion() {
            self.board = None;
        } else if board.read(cx).is_settled() {
            board.update(cx, |board, cx| board.leave(cx));
            self.after_flight(cx, move |this, _| {
                this.board.take_if(|open| *open == board);
            });
        }
        cx.notify();
    }

    /// カバーやボードが飛び終わってから行う。
    fn after_flight(
        &self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let flight = Duration::from_millis(FLIGHT);
            cx.background_executor().timer(flight).await;
            this.update(cx, |this, cx| {
                run(this, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 1つ前の画面へ戻る。
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(board) = &self.board {
            if !board.update(cx, |board, cx| board.step_back(cx)) {
                self.close_board(cx);
            }
            return;
        }
        let Some(detail) = self.detail.take() else {
            self.activity = None;
            return cx.notify();
        };
        if self.activity.is_none() {
            let detail = detail.read(cx);
            let (id, from) = (detail.game_id(), detail.cover_bounds());
            self.land(id, from, window, cx);
        }
        cx.notify();
    }

    /// 一覧まで戻る。
    pub fn show_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.activity, self.board) = (None, None);
        self.go_back(window, cx);
    }

    pub fn open_activity(&mut self, cx: &mut Context<Self>) {
        self.detail = None;
        let library = self.library.clone();
        let (page, back) = (cx.weak_entity(), cx.weak_entity());
        let shelf = Shelf {
            title: "プレイ記録",
            icon: Icon::Games,
            read: Library::activity,
            find: |library, id| {
                let game = library.game(id)?;
                Some((game.title.clone().into(), game.cover_path.clone()))
            },
            open: Rc::new(move |id, from, window, cx| {
                page.update(cx, |page, cx| page.open_detail(id, Some(from), window, cx))
                    .ok();
            }),
            back: Rc::new(move |window, cx| {
                back.update(cx, |page, cx| page.go_back(window, cx)).ok();
            }),
        };
        self.activity = Some(cx.new(|cx| ActivityView::new(library, shelf, cx)));
        cx.notify();
    }

    /// 開いたときの逆に、カバーを一覧へ飛ばす。
    fn land(&mut self, id: i64, from: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let games = self.library.read(cx).games();
        let place = self.visible(cx).iter().position(|&ix| games[ix].id == id);
        let Some(place) = place.filter(|_| !cx.reduce_motion() && !from.is_empty()) else {
            return;
        };
        // 検索から開いたゲームは、一覧では見えていない所にあるかもしれない。
        let scrolled = self.scroll_to_show(place / self.columns(window), window);
        self.scroll.jump_to(scrolled);
        self.landings += 1;
        let number = self.landings;
        self.landing = Some(Landing {
            number,
            id,
            from,
            to: Anchor::default(),
        });
        self.after_flight(cx, move |this, _| {
            this.landing.take_if(|landing| landing.number == number);
        });
    }

    /// 一覧のほうでは、飛んでいる間、カバーのあった場所を空けておく。
    fn landing_place(&self, id: i64) -> Option<Anchor> {
        let landing = self.landing.as_ref().filter(|landing| landing.id == id)?;
        Some(landing.to.clone())
    }

    fn render_landing(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let Landing {
            number,
            id,
            from,
            to,
        } = self.landing.as_ref()?;
        let game = self.library.read(cx).game(*id)?;
        let theme = theme(cx);
        let radius = match self.mode {
            ListView::Grid => theme.radius.cover,
            ListView::Table => theme.radius.small.min(6.),
        };
        let picture = div()
            .absolute()
            .rounded(px(radius))
            .shadow(theme.shadow(24.))
            .child(cover(game, radius, true, cx));
        let (from, to, area) = (*from, to.clone(), self.area.clone());
        let flight =
            picture.with_animation(("landing", *number), entrance(FLIGHT), move |this, t| {
                let mut target = to.bounds();
                if target.is_empty() {
                    target = from;
                }
                let mix = |from: Pixels, to: Pixels| from + (to - from) * t;
                let origin = area.bounds().origin;
                this.left(mix(from.left(), target.left()) - origin.x)
                    .top(mix(from.top(), target.top()) - origin.y)
                    .w(mix(from.size.width, target.size.width))
                    .h(mix(from.size.height, target.size.height))
            });
        Some(deferred(flight))
    }

    /// 開かなくても、評価や最後のメモまで分かるようにする。ないものは書かない。
    fn render_peek(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let (id, memo) = self.peeked.as_ref()?;
        let game = self.library.read(cx).game(*id)?;
        let mut facts = Vec::new();
        if game.total_seconds > 0 {
            facts.push((Icon::Clock, format_duration(game.total_seconds)));
        }
        if let Some(time) = game.last_played {
            facts.push((Icon::Calendar, format_date(time)));
        }
        if let Some(found) = game.achievements {
            let text = format!("{} / {}", found.unlocked, found.total);
            facts.push((Icon::Certificate, text));
        }
        let summary = Summary {
            title: game.title.clone().into(),
            glyph: status_glyph(game.status, 16., cx),
            status: game.status.label(),
            rating: game.rating,
            facts,
            memo: memo.clone(),
        };
        self.peek.render(summary, window, cx)
    }

    fn visible(&self, cx: &App) -> Vec<usize> {
        let games = self.library.read(cx).games();
        match &self.reorder {
            Some(reorder) => reorder.positions(games),
            None => visible_games(games, self.status, "", self.sort, self.reversed),
        }
    }

    /// 絞り込みや並び順が変わったら、先頭から見せる。
    fn list_changed(&mut self, cx: &mut Context<Self>) {
        self.cursor = 0;
        self.scroll.jump_to(0.);
        cx.notify();
    }

    fn start_wave(&mut self) {
        self.wave = Wave::new(self.wave.number + 1);
    }

    /// `place` はカバーの場所。少し待つと、その横に詳しい内容が出る。
    fn hover(&mut self, id: i64, inside: bool, place: &Anchor, cx: &mut Context<Self>) {
        let inside = inside && self.reorder.is_none();
        // 隣へ移ったときは、隣に乗った知らせが先に届くことがある。
        let next = match inside {
            true => Some(id),
            false => self.hovered.filter(|&hovered| hovered != id),
        };
        if self.hovered != next {
            self.hovered = next;
            match next {
                Some(id) => self.peek.wait(
                    place.clone(),
                    cx,
                    |this| &mut this.peek,
                    move |this, cx| {
                        let memos = this
                            .library
                            .update(cx, |library, cx| library.memos(Subject::Game(id), cx));
                        let last = memos.and_then(|memos| Some(memos.first()?.text.clone().into()));
                        this.peeked = Some((id, last));
                    },
                ),
                None => self.peek.close(),
            }
            cx.notify();
        }
    }

    /// カバーの反射が、マウスに合わせて動く。
    fn point_at(&mut self, pointer: Point<f32>, cx: &mut Context<Self>) {
        if self.pointer != pointer {
            self.pointer = pointer;
            cx.notify();
        }
    }

    fn show_status(&mut self, status: Option<Status>, cx: &mut Context<Self>) {
        self.status = status;
        self.start_wave();
        self.list_changed(cx);
    }

    fn sort_by(&mut self, sort: SortKey, reversed: bool, cx: &mut Context<Self>) {
        self.set_sort(sort, reversed, cx);
        self.start_wave();
        self.list_changed(cx);
    }

    fn set_sort(&mut self, sort: SortKey, reversed: bool, cx: &mut Context<Self>) {
        self.sort = sort;
        self.reversed = reversed;
        self.library.update(cx, |library, cx| {
            library.change_settings(cx, |settings| {
                (settings.sort, settings.reversed) = (sort, reversed);
            });
        });
    }

    fn set_mode(&mut self, mode: ListView, cx: &mut Context<Self>) {
        self.mode = mode;
        self.start_wave();
        self.library.update(cx, |library, cx| {
            library.change_settings(cx, |settings| settings.view = mode);
        });
        self.list_changed(cx);
    }

    fn columns(&self, window: &Window) -> usize {
        match self.mode {
            ListView::Grid => Tile::fit(window).columns,
            ListView::Table => 1,
        }
    }

    fn on_list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible(cx);
        if !self.list_focus.is_focused(window) || visible.is_empty() {
            return;
        }
        let (columns, last) = (self.columns(window), visible.len() - 1);
        let cursor = self.cursor.min(last);
        let next = match event.keystroke.key.as_str() {
            "left" => cursor.saturating_sub(1),
            "right" => cursor + 1,
            "up" if cursor >= columns => cursor - columns,
            "down" if cursor / columns < last / columns => cursor + columns,
            "home" => 0,
            "end" => last,
            "enter" => {
                if let Some(game) = self.library.read(cx).games().get(visible[cursor]) {
                    self.open_detail(game.id, None, window, cx);
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.cursor = next.min(last);
        self.reveal(self.cursor / columns, window);
        cx.notify();
    }

    /// キーボードで選んだ行が、見出しの下や画面の外に隠れないようにする。
    fn reveal(&self, row: usize, window: &Window) {
        self.scroll.glide_to(self.scroll_to_show(row, window));
    }

    /// その行がすべて見えるように、いまの場所からいちばん少なく動かした先。
    fn scroll_to_show(&self, row: usize, window: &Window) -> f32 {
        let (top, height) = match self.mode {
            ListView::Grid => (LIST_TOP, Tile::fit(window).row_height()),
            ListView::Table => (0., table::ROW_HEIGHT),
        };
        let start = row as f32 * height;
        let room = self.scroll.handle().bounds().size.height.as_f32() - top - height;
        let scrolled = self.scroll.scrolled();
        scrolled.clamp((start - room.max(0.)).min(start), start)
    }

    fn on_drop(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let exe = paths
            .paths()
            .iter()
            .find(|path| has_extension(path, &["exe"]));
        match exe {
            Some(exe) => open_add_form(self.library.clone(), Some(exe.clone()), window, cx),
            None => show_toast(
                Toast::new(
                    Severity::Info,
                    "ゲームの実行ファイル（.exe）をドロップしてください",
                ),
                cx,
            ),
        }
    }

    fn open_game_menu(
        &mut self,
        id: i64,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(game) = self.library.read(cx).game(id) else {
            return;
        };
        let running = self.library.read(cx).is_running(id);
        self.peek.close();
        let mut items = vec![
            MenuItem::new(play_label(game))
                .icon(Icon::Play)
                .disabled(running || !game.can_launch())
                .on_click({
                    let library = self.library.clone();
                    move |_, cx| play(&library, id, cx)
                }),
            MenuItem::new("編集").icon(Icon::Edit).on_click({
                let library = self.library.clone();
                move |window, cx| forms::open_edit_form(library.clone(), id, window, cx)
            }),
            MenuItem::separator(),
            MenuItem::header("ステータス"),
        ];
        items.extend(Status::ALL.map(|status| {
            let library = self.library.clone();
            MenuItem::new(status.label())
                .mark(Some(status_mark(status, cx)))
                .checked(status == game.status)
                .on_click(move |_, cx| set_status(&library, id, status, cx))
        }));
        items.push(MenuItem::separator());
        items.push(
            MenuItem::new("削除")
                .icon(Icon::Delete)
                .destructive()
                .on_click({
                    let library = self.library.clone();
                    move |window, cx| confirm_delete(&library, id, window, cx)
                }),
        );
        let anchor = Bounds::new(position, size(px(0.), px(0.)));
        open_menu(anchor, items, window, cx);
    }

    /// 見出しを押すと、どのステータスのゲームを見るかを選べる。
    fn render_heading(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let glyph = self.status.map(|status| status_glyph(status, 22., cx));
        let view = cx.entity();
        let open = move |anchor: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            view.update(cx, |this, cx| this.open_status_menu(anchor, window, cx));
        };
        title_menu(status_title(self.status), glyph, open, cx)
    }

    fn open_status_menu(
        &self,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let games = self.library.read(cx).games();
        let choices = std::iter::once(None).chain(Status::ALL.map(Some));
        let items = choices.map(|status| {
            let count = games
                .iter()
                .filter(|game| status.is_none_or(|status| game.status == status))
                .count();
            let view = cx.entity();
            MenuItem::new(status.map_or("すべて", Status::label))
                .mark(Some(match status {
                    Some(status) => status_mark(status, cx),
                    None => Mark::Icon(Icon::Library, theme(cx).text_secondary),
                }))
                .detail(count.to_string())
                .checked(status == self.status)
                .on_click(move |_, cx| view.update(cx, |this, cx| this.show_status(status, cx)))
        });
        open_menu(anchor, items.collect(), window, cx);
    }

    /// 並び順だけを文字で見せ、更新はアイコン、たまにしか使わないものは「その他」にしまう。
    fn render_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let view = cx.entity();
        let sort = Select::new(
            "sort",
            SortKey::ALL.map(SortKey::label),
            SortKey::ALL
                .iter()
                .position(|&key| key == self.sort)
                .unwrap_or_default(),
            move |ix, _, cx| {
                view.update(cx, |this, cx| this.sort_by(SortKey::ALL[ix], false, cx));
            },
        )
        .marks(SortKey::ALL.map(|sort| Mark::Icon(sort_icon(sort), theme.text_secondary)));
        let refreshing = self.library.read(cx).is_refreshing();
        let more = Anchor::default();
        surface(theme.card, theme.radius.control + 4., 16., cx)
            .flex()
            .items_center()
            .flex_shrink_0()
            .p(px(4.))
            .gap(px(2.))
            .child(sort.kind(ButtonKind::Subtle).width(176.))
            .child(
                Button::new("activity")
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::Histogram)
                    .tooltip("プレイ記録")
                    .on_click(cx.listener(|this, _, _, cx| this.open_activity(cx))),
            )
            .child(
                Button::new("refresh")
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::ArrowSync)
                    .spinning(refreshing)
                    .tooltip("ゲームの情報を更新")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.library.update(cx, Library::refresh);
                    })),
            )
            .child(
                div().relative().child(more.marker()).child(
                    Button::new("more")
                        .kind(ButtonKind::Subtle)
                        .icon(Icon::More)
                        .tooltip("その他")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_more_menu(more.bounds(), window, cx);
                        })),
                ),
            )
    }

    fn open_more_menu(&self, anchor: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mode = |label: &'static str, mode: ListView| {
            let view = cx.entity();
            MenuItem::new(label)
                .icon(match mode {
                    ListView::Grid => Icon::Grid,
                    ListView::Table => Icon::List,
                })
                .checked(mode == self.mode)
                .on_click(move |_, cx| view.update(cx, |this, cx| this.set_mode(mode, cx)))
        };
        let [import, riot, add] = [(); 3].map(|()| self.library.clone());
        let items = vec![
            mode("カバーで表示", ListView::Grid),
            mode("表で表示", ListView::Table),
            MenuItem::separator(),
            MenuItem::new("Steamのゲームを選んで追加")
                .icon(Icon::ArrowDownload)
                .on_click(move |window, cx| open_steam_import(import.clone(), window, cx)),
            MenuItem::new("LoLとTFTの記録を取り込む")
                .icon(Icon::Trophy)
                .on_click(move |window, cx| open_riot_form(riot.clone(), window, cx)),
            MenuItem::new("ゲームを手動で追加")
                .icon(Icon::Add)
                .on_click(move |window, cx| open_add_form(add.clone(), None, window, cx)),
        ];
        open_menu(anchor, items, window, cx);
    }

    /// まだ1本もないとき。ここでだけ、追加する方法をはっきり見せる。
    fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .child(div().subtitle().pb_2().child("まだゲームがありません"))
            .child(
                Button::new("welcome-steam")
                    .kind(ButtonKind::Accent)
                    .icon(Icon::ArrowDownload)
                    .label("Steamのゲームを追加")
                    .on_click(cx.listener(|this, _, window, cx| {
                        open_steam_import(this.library.clone(), window, cx);
                    })),
            )
            .child(
                Button::new("welcome-add")
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::Add)
                    .label("手動で追加")
                    .on_click(cx.listener(|this, _, window, cx| {
                        open_add_form(this.library.clone(), None, window, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.visible(cx);
        if self.library.read(cx).games().is_empty() {
            return self.render_welcome(cx);
        }
        if visible.is_empty() {
            return h_flex()
                .flex_1()
                .justify_center()
                .text_color(theme(cx).text_secondary)
                .child("このステータスのゲームはありません")
                .into_any_element();
        }
        let cursor = (self.list_focus.is_focused(window) && window.last_input_was_keyboard())
            .then_some(self.cursor.min(visible.len() - 1));
        // 見えている行だけを描画するので、本数が増えても重くならない。
        let list = match self.mode {
            ListView::Grid => {
                let tile = Tile::fit(window);
                let rows = visible.len().div_ceil(tile.columns);
                uniform_list(
                    "games",
                    rows,
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        this.render_tiles(range, &visible, tile, cursor, cx)
                    }),
                )
                .pt(px(LIST_TOP))
                .pb(px(PAGE_MARGIN - TILE_PADDING))
            }
            ListView::Table => uniform_list(
                "games",
                visible.len(),
                cx.processor(move |this, range: Range<usize>, window, cx| {
                    this.render_rows(range, &visible, cursor, window, cx)
                }),
            ),
        };
        // 表は1枚のカードに、カバーはページに直接並べる。
        let (frame, bar) = match self.mode {
            ListView::Grid => (div(), scrollbar("games", &self.scroll).below(PAGE_TOP)),
            ListView::Table => (
                card(cx)
                    .mx(px(PAGE_MARGIN))
                    .mt(px(PAGE_TOP + 8.))
                    .mb_6()
                    .overflow_hidden()
                    .child(self.render_table_header(window, cx)),
                scrollbar("games", &self.scroll),
            ),
        };
        frame
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("game-list")
                    .role(Role::List)
                    .track_focus(&self.list_focus)
                    .tab_index(0)
                    .on_key_down(cx.listener(Self::on_list_key))
                    .on_drag_move::<Dragged>(cx.listener(|this, _, _, cx| {
                        this.peek.close();
                        cx.notify();
                    }))
                    .on_scroll(cx.listener(|this, _, _, cx| {
                        this.peek.close();
                        cx.notify();
                    }))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list.track_scroll(&self.list).size_full())
                    .child(self.scroll.driver())
                    .child(bar),
            )
            .into_any_element()
    }
}

impl Render for GamesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let base = div()
            .id("games-page")
            .relative()
            .size_full()
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go_back(window, cx)),
            )
            .child(self.area.marker());
        if let Some(detail) = &self.detail {
            // ボードが広がりきったら、後ろの詳細は描かない。Tabキーでも選べなくなる。
            let covered = self.board.as_ref();
            let covered = covered.is_some_and(|board| board.read(cx).is_settled());
            return base
                .children((!covered).then(|| detail.clone()))
                .children(self.board.clone());
        }
        if let Some(activity) = &self.activity {
            return base.child(activity.clone());
        }
        self.advance_reorder(window, cx);
        let hover = theme(cx).control;
        let header = h_flex()
            .w_full()
            .justify_between()
            .gap_4()
            .child(self.render_heading(cx))
            .child(self.render_tools(cx));
        // 表では、中身がカードの中でスクロールするので、見出しの下をくぐらない。
        let under = (self.mode == ListView::Grid).then_some(&self.scroll);
        let list = v_flex()
            .relative()
            .size_full()
            .child(self.render_list(window, cx))
            .child(page_header(header, under, PAGE_MARGIN, cx));
        // 詳細から戻ったときにも、ふわりと現れる。
        base.drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(hover))
            .on_drop(cx.listener(Self::on_drop))
            .child(list.with_animation("list-in", entrance(260), |this, t| this.opacity(t)))
            .children(self.render_landing(cx))
            .children(self.render_peek(window, cx))
    }
}

fn status_title(status: Option<Status>) -> &'static str {
    match status {
        None => "すべてのゲーム",
        Some(status) => status.label(),
    }
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| {
        extensions
            .iter()
            .any(|name| extension.eq_ignore_ascii_case(name))
    })
}

fn play_label(game: &Game) -> &'static str {
    match game.steam_appid.is_some() && game.install_dir.is_none() {
        true => "Steamでインストール",
        false => "プレイ",
    }
}

fn play(library: &Entity<Library>, id: i64, cx: &mut App) {
    library.update(cx, |library, cx| library.launch(id, cx));
}

fn set_status(library: &Entity<Library>, id: i64, status: Status, cx: &mut App) {
    library.update(cx, |library, cx| library.set_status(id, status, cx));
}

/// ステータスを見分けるための色。
fn status_color(status: Status, cx: &App) -> Hsla {
    match status {
        Status::Backlog => theme(cx).text_secondary,
        Status::Playing => rgb(0x2f7bff).into(),
        Status::Paused => rgb(0xf59324).into(),
        Status::Cleared => rgb(0x1fae78).into(),
        Status::Completed => rgb(0x8a63e8).into(),
    }
}

fn status_icon(status: Status) -> Icon {
    match status {
        Status::Backlog => Icon::CircleHint,
        Status::Playing => Icon::PlayCircle,
        Status::Paused => Icon::PauseCircle,
        Status::Cleared => Icon::CheckmarkCircle,
        Status::Completed => Icon::Trophy,
    }
}

/// 色の付いた、ステータスのアイコン。
fn status_glyph(status: Status, size: f32, cx: &App) -> Svg {
    icon(status_icon(status), size).text_color(status_color(status, cx))
}

/// 選択肢に付ける、同じアイコン。
fn status_mark(status: Status, cx: &App) -> Mark {
    Mark::Icon(status_icon(status), status_color(status, cx))
}

fn sort_icon(sort: SortKey) -> Icon {
    match sort {
        SortKey::RecentlyPlayed => Icon::History,
        SortKey::Title => Icon::SortTitle,
        SortKey::PlayTime => Icon::Clock,
        SortKey::Achievements => Icon::Certificate,
        SortKey::Rating => Icon::Star,
        SortKey::Added => Icon::CalendarAdd,
        SortKey::Manual => Icon::DragHandle,
    }
}

fn confirm_delete(library: &Entity<Library>, id: i64, window: &mut Window, cx: &mut App) {
    let Some(title) = library.read(cx).game(id).map(|game| game.title.clone()) else {
        return;
    };
    let library = library.clone();
    confirm(
        format!("「{title}」を一覧から削除しますか？"),
        "プレイ履歴とメモも消え、元に戻せません。ゲーム本体は残ります。",
        "削除",
        window,
        cx,
        move |_, cx| library.update(cx, |library, cx| library.delete_game(id, cx)),
    );
}

fn cover(game: &Game, radius: f32, show_title: bool, cx: &App) -> Div {
    let title = show_title.then_some(game.title.as_str());
    components::cover(game.cover_path.as_deref(), title, radius, cx)
}
