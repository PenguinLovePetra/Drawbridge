//! 1本のゲームの詳細。起動、ステータス、評価、メモ、プレイ履歴。

use std::time::Duration;

use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Bounds, Context, Entity, ExternalPaths,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
    Subscription, WeakEntity, Window, deferred, div, point, px, size,
};

use super::history::History;
use super::{
    FLIGHT, GamesPage, confirm_delete, cover, forms, has_extension, play, play_label, set_status,
    status_mark,
};
use crate::app::Library;
use crate::domain::{Game, Status, Subject, duration_parts, format_date, format_duration};
use crate::ui::components::layers::{open_menu, show_toast};
use crate::ui::components::motion::{entrance, figure, rise};
use crate::ui::components::{
    Anchor, Button, ButtonKind, CONTROL_HEIGHT, CardShadows, MenuItem, PAGE_GAP, PAGE_TOP, Rating,
    Scroll, Select, Severity, Toast, h_flex, page, section, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::memos::Memos;
use crate::ui::theme::{TextRamp as _, theme};
use crate::ui::{PAGE_MARGIN, page_left};

/// 総プレイ時間の大きさ。このページで一番目立たせる。
const FIGURE: f32 = 44.;
const COVER_WIDTH: f32 = 236.;

pub struct DetailView {
    library: Entity<Library>,
    page: WeakEntity<GamesPage>,
    game_id: i64,
    /// 一覧でのカバーの場所。飛び終わったら `None`。
    from: Option<Bounds<Pixels>>,
    /// このページでのカバーの場所。
    cover: Anchor,
    memos: Entity<Memos>,
    history: Entity<History>,
    shadows: CardShadows,
    scroll: Scroll,
    _subscription: Subscription,
}

impl DetailView {
    pub fn new(
        library: Entity<Library>,
        page: WeakEntity<GamesPage>,
        game_id: i64,
        from: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let from = from.filter(|_| !cx.reduce_motion());
        if from.is_some() {
            cx.spawn(async move |this, cx| {
                let flight = Duration::from_millis(FLIGHT);
                cx.background_executor().timer(flight).await;
                this.update(cx, |this, cx| {
                    this.from = None;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let subscription = cx.observe(&library, |_, _, cx| cx.notify());
        let shadows = CardShadows::default();
        let memos = cx.new(|cx| {
            let subject = Subject::Game(game_id);
            Memos::new(library.clone(), subject, shadows.clone(), window, cx)
        });
        let history = cx.new(|cx| History::new(library.clone(), game_id, shadows.clone(), cx));
        DetailView {
            library,
            page,
            game_id,
            from,
            cover: Anchor::default(),
            memos,
            history,
            shadows,
            scroll: Scroll::default(),
            _subscription: subscription,
        }
    }

    pub fn game_id(&self) -> i64 {
        self.game_id
    }

    pub fn cover_bounds(&self) -> Bounds<Pixels> {
        self.cover.bounds()
    }

    fn on_drop(&mut self, paths: &ExternalPaths, _: &mut Window, cx: &mut Context<Self>) {
        let image = paths
            .paths()
            .iter()
            .find(|path| has_extension(path, forms::IMAGE_EXTENSIONS));
        let Some(image) = image.cloned() else {
            let toast = Toast::new(Severity::Info, "カバーにする画像をドロップしてください");
            return show_toast(toast, cx);
        };
        let id = self.game_id;
        self.library
            .update(cx, |library, cx| library.set_cover(id, image, cx));
    }

    fn render_header(&self, game: &Game, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = game.id;
        let more = Anchor::default();
        h_flex()
            .w_full()
            .gap(px(10.))
            .child(
                Button::new("back")
                    .kind(ButtonKind::Raised)
                    .icon(Icon::ArrowLeft)
                    .tooltip("戻る (Alt+←)")
                    .on_click({
                        // この画面を書き換えずに呼ぶ。戻る側が、この画面のカバーの場所を読む。
                        let page = self.page.clone();
                        move |_, window, cx| {
                            page.update(cx, |page, cx| page.go_back(window, cx)).ok();
                        }
                    }),
            )
            .child(
                div()
                    .font(theme(cx).display.clone())
                    .title()
                    .pl_1()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(game.title.clone()),
            )
            .child(
                div().relative().child(more.marker()).child(
                    Button::new("detail-more")
                        .kind(ButtonKind::Raised)
                        .icon(Icon::More)
                        .tooltip("その他")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let (edit, delete) = (this.library.clone(), this.library.clone());
                            let items = vec![
                                MenuItem::new("編集").icon(Icon::Edit).on_click(
                                    move |window, cx| {
                                        forms::open_edit_form(edit.clone(), id, window, cx);
                                    },
                                ),
                                MenuItem::new("削除")
                                    .icon(Icon::Delete)
                                    .destructive()
                                    .on_click(move |window, cx| {
                                        confirm_delete(&delete, id, window, cx);
                                    }),
                            ];
                            open_menu(more.bounds(), items, window, cx);
                        })),
                ),
            )
    }

    fn render_summary(
        &self,
        game: &Game,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = game.id;
        let running = self.library.read(cx).is_running(id);
        let label = match (running, game.can_launch()) {
            (true, _) => "プレイを記録中",
            (false, true) => play_label(game),
            (false, false) => "実行ファイル未設定",
        };
        let radius = theme(cx).radius.cover;
        let picture = div()
            .rounded(px(radius))
            .shadow(theme(cx).shadow(30.))
            .child(cover(game, radius, true, cx));
        let size = size(px(COVER_WIDTH), px(COVER_WIDTH * 1.5));
        let picture = match self.from {
            None => picture.size_full().into_any_element(),
            Some(from) => {
                let landing = point(px(page_left(window) + PAGE_MARGIN), px(PAGE_TOP + PAGE_GAP));
                let away = from.origin - landing;
                let flight = picture.absolute().with_animation(
                    "flight",
                    entrance(FLIGHT),
                    move |this, t| {
                        this.left(away.x * (1. - t))
                            .top(away.y * (1. - t))
                            .w(from.size.width + (size.width - from.size.width) * t)
                            .h(from.size.height + (size.height - from.size.height) * t)
                    },
                );
                // 飛んでいる間は、ほかのカードより手前に描く。
                deferred(flight).into_any_element()
            }
        };
        v_flex()
            .flex_shrink_0()
            .w(size.width)
            .gap_4()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(size.height)
                    .child(self.cover.marker())
                    .child(picture),
            )
            .child(
                Button::new("launch")
                    .kind(ButtonKind::Accent)
                    .fill()
                    .icon(Icon::Play)
                    .label(label)
                    .disabled(running || !game.can_launch())
                    .on_click(cx.listener(move |this, _, _, cx| play(&this.library, id, cx))),
            )
    }

    fn render_time(&self, game: &Game, cx: &App) -> impl IntoElement + use<> {
        let secondary = theme(cx).text_secondary;
        let played = game.last_played.map(|time| {
            h_flex()
                .gap_2()
                .text_color(secondary)
                .child(icon(Icon::Calendar, 16.).text_color(secondary))
                .child(format!("最後に遊んだ日 {}", format_date(time)))
        });
        v_flex()
            .px_1()
            .child(figure(
                "time",
                duration_parts(game.total_seconds),
                FIGURE,
                cx,
            ))
            .children(played)
    }

    fn render_state(&self, game: &Game, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = game.id;
        let library = self.library.clone();
        let status = Select::new(
            "game-status",
            Status::ALL.map(Status::label),
            Status::ALL
                .iter()
                .position(|&status| status == game.status)
                .unwrap_or_default(),
            move |ix, _, cx| set_status(&library, id, Status::ALL[ix], cx),
        )
        .width(156.)
        .marks(Status::ALL.map(|status| status_mark(status, cx)));
        let library = self.library.clone();
        let rating = Rating::new("rating", game.rating, move |rating, _, cx| {
            library.update(cx, |library, cx| library.set_rating(id, rating, cx));
        });
        let secondary = theme(cx).text_secondary;
        let row = |glyph: Icon, label: &'static str, control: AnyElement| {
            h_flex()
                .gap_3()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .w(px(104.))
                        .gap_2()
                        .text_color(secondary)
                        .child(icon(glyph, 18.).text_color(secondary))
                        .child(label),
                )
                .child(control)
        };
        // Steamから写すだけの数なので、変えられない。
        let achievements = game.achievements.map(|found| {
            h_flex()
                .h(px(CONTROL_HEIGHT))
                .items_end()
                .child(figure(
                    "achievements",
                    [(i64::from(found.unlocked), "")],
                    20.,
                    cx,
                ))
                .child(
                    div()
                        .pb(px(3.))
                        .text_color(secondary)
                        .child(format!("/ {}", found.total)),
                )
                .into_any_element()
        });
        self.shadows
            .card(cx)
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(row(Icon::Flag, "ステータス", status.into_any_element()))
            .child(row(Icon::Star, "評価", rating.into_any_element()))
            .children(achievements.map(|found| row(Icon::Certificate, "実績", found)))
    }

    /// 1年分の記録。押した日が、上のカレンダーに出る。
    fn render_year(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const PADDING: f32 = 21.;
        let page = window.viewport_size().width.as_f32() - page_left(window);
        let width = page - PAGE_MARGIN * 2. - COVER_WIDTH - 24. - PADDING * 2.;
        let year = self.history.read(cx).year().clone();
        year.update(cx, |year, _| year.fit(width));
        let (seconds, days) = year.read(cx).totals();
        let total = h_flex()
            .gap_3()
            .text_color(theme(cx).text_secondary)
            .child(format_duration(seconds))
            .child(format!("{days}日"));
        let section = section(Icon::Histogram, "直近1年", Some(total), &self.shadows, cx);
        div().flex().child(section.child(year))
    }
}

impl Render for DetailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(game) = self.library.read(cx).game(self.game_id).cloned() else {
            return div().into_any_element();
        };
        let hover = theme(cx).control;
        let content = div()
            .flex()
            .items_start()
            .gap_6()
            .px(px(PAGE_MARGIN))
            .pb_8()
            .child(self.render_summary(&game, window, cx))
            .child(rise(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_4()
                    .child(self.shadows.layer())
                    .child(self.render_time(&game, cx))
                    .child(self.render_state(&game, cx))
                    .child(
                        // 幅が足りなければ縦に並ぶ。
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_4()
                            .child(self.memos.clone())
                            .child(self.history.clone()),
                    )
                    .child(self.render_year(window, cx)),
                "cards-in",
                80,
            ));
        v_flex()
            .id("detail-page")
            .size_full()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(hover))
            .on_drop(cx.listener(Self::on_drop))
            .child(page(
                "detail",
                &self.scroll,
                self.render_header(&game, cx),
                content,
                cx,
            ))
            .into_any_element()
    }
}
