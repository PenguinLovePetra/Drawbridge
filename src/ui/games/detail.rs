//! 1本のゲームの詳細。起動、進捗、評価、メモ、プレイ履歴。

use std::time::Duration;

use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Div,
    ElementId, Entity, ExternalPaths, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, Styled as _, Subscription, WeakEntity, Window, deferred, div, point,
    prelude::FluentBuilder as _, px, size,
};

use super::history::History;
use super::{
    FLIGHT, GamesPage, confirm_delete, cover, forms, has_extension, play, play_label, set_status,
    status_mark,
};
use crate::app::Library;
use crate::domain::{
    Game, ProgressLog, Status, duration_parts, format_date, format_date_time, format_duration,
};
use crate::ui::components::layers::{open_menu, show_toast};
use crate::ui::components::motion::{entrance, figure, rise};
use crate::ui::components::{
    Anchor, Button, ButtonKind, CardShadows, MenuItem, PAGE_GAP, PAGE_TOP, Rating, Scroll, Select,
    Severity, Slider, SliderEvent, TextInput, Toast, h_flex, page, scroll_area, v_flex,
};
use crate::ui::icon::{Icon, icon};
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
    /// スライダーを動かしている間の値。離したときに保存する。
    progress: u8,
    slider: Entity<Slider>,
    memo: Entity<TextInput>,
    logs: Vec<ProgressLog>,
    history: Entity<History>,
    shadows: CardShadows,
    scroll: Scroll,
    logs_scroll: Scroll,
    _subscriptions: Vec<Subscription>,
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
        let progress = library
            .read(cx)
            .game(game_id)
            .map_or(0, |game| game.progress);
        let slider = cx.new(|cx| Slider::new("progress", "進捗", progress, cx));
        let memo = cx.new(|cx| {
            TextInput::new("memo", "進捗メモ", window, cx)
                .placeholder("どこまで進んだか、次にやることなど")
                .multiline()
        });
        let subscriptions = vec![
            cx.observe(&library, |this, _, cx| this.reload(cx)),
            cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| match *event {
                SliderEvent::Changed(progress) => {
                    this.progress = progress;
                    cx.notify();
                }
                SliderEvent::Committed(progress) => {
                    let id = this.game_id;
                    this.library
                        .update(cx, |library, cx| library.set_progress(id, progress, cx));
                }
            }),
        ];
        let shadows = CardShadows::default();
        let history = cx.new(|cx| History::new(library.clone(), game_id, shadows.clone(), cx));
        let mut view = DetailView {
            library,
            page,
            game_id,
            from,
            cover: Anchor::default(),
            progress,
            slider,
            memo,
            logs: Vec::new(),
            history,
            shadows,
            scroll: Scroll::default(),
            logs_scroll: Scroll::default(),
            _subscriptions: subscriptions,
        };
        view.reload(cx);
        view
    }

    pub fn game_id(&self) -> i64 {
        self.game_id
    }

    pub fn cover_bounds(&self) -> Bounds<Pixels> {
        self.cover.bounds()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let id = self.game_id;
        let logs = self.library.update(cx, |library, cx| library.memos(id, cx));
        if let Some(logs) = logs {
            self.logs = logs;
        }
        cx.notify();
    }

    fn save_memo(&mut self, cx: &mut Context<Self>) {
        let text = self.memo.read(cx).text().trim().to_owned();
        let (id, progress) = (self.game_id, self.progress);
        let saved = self
            .library
            .update(cx, |library, cx| library.add_memo(id, progress, &text, cx));
        if saved {
            self.memo.update(cx, |memo, cx| memo.set_text("", cx));
            self.logs_scroll.jump_to(0.);
        }
    }

    fn delete_log(&mut self, log: &ProgressLog, cx: &mut Context<Self>) {
        let (game_id, log) = (self.game_id, log.clone());
        let library = self.library.clone();
        if library.update(cx, |library, cx| library.delete_memo(log.id, cx)) {
            let undo = move |_: &mut Window, cx: &mut App| {
                library.update(cx, |library, cx| library.restore_memo(game_id, &log, cx));
            };
            show_toast(
                Toast::new(Severity::Info, "メモを削除しました").action("元に戻す", undo),
                cx,
            );
        }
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
        let progress = h_flex().flex_1().gap_3().child(self.slider.clone()).child(
            // 桁が増えても、単位は右端から動かない。
            h_flex()
                .w(px(64.))
                .flex_shrink_0()
                .justify_end()
                .child(figure(
                    "percent",
                    [(i64::from(self.progress), "%")],
                    20.,
                    cx,
                )),
        );
        self.shadows
            .card(cx)
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(row(Icon::Flag, "ステータス", status.into_any_element()))
            .child(row(Icon::Trend, "進捗", progress.into_any_element()))
            .child(row(Icon::Star, "評価", rating.into_any_element()))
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

    fn render_logs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let secondary = theme(cx).text_secondary;
        let empty = self.memo.read(cx).text().trim().is_empty();
        let logs = v_flex().pr_3().children(self.logs.iter().map(|log| {
            let entry = log.clone();
            v_flex()
                .group("record")
                .pb_3()
                .child(
                    h_flex()
                        .gap_3()
                        .caption()
                        .text_color(secondary)
                        .child(format_date_time(log.created_at))
                        .child(format!("{}%", log.progress))
                        .child(div().flex_1())
                        .child(delete_button(
                            ("delete-log", log.id as u64),
                            cx.listener(move |this, _, _, cx| this.delete_log(&entry, cx)),
                        )),
                )
                .child(div().pr_8().child(log.text.clone()))
        }));
        section(Icon::Note, "進捗メモ", None::<Div>, &self.shadows, cx)
            .child(self.memo.clone())
            // 書き始めるまでは、保存するものがない。
            .when(!empty, |this| {
                this.child(
                    h_flex().justify_end().child(
                        Button::new("save-memo")
                            .icon(Icon::Save)
                            .label(format!("進捗{}%で記録", self.progress))
                            .on_click(cx.listener(|this, _, _, cx| this.save_memo(cx))),
                    ),
                )
            })
            // メモが増えても、隣のプレイ履歴より長くはならず、中でスクロールする。
            .child(
                scroll_area("logs", &self.logs_scroll, logs)
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_h(px(180.)),
            )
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
                            .child(self.render_logs(cx))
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

pub(super) fn section(
    glyph: Icon,
    title: &'static str,
    action: Option<impl IntoElement>,
    shadows: &CardShadows,
    cx: &App,
) -> Div {
    shadows
        .card(cx)
        .flex()
        .flex_col()
        .flex_1()
        .flex_basis(px(340.))
        .min_w_0()
        .gap_3()
        .p_5()
        .child(
            h_flex()
                .h(px(36.))
                .justify_between()
                .child(
                    h_flex()
                        .gap_2()
                        .body_strong()
                        .child(icon(glyph, 18.).text_color(theme(cx).text_secondary))
                        .child(title),
                )
                .children(action),
        )
}

/// 記録を読むときに目立たないよう、その行にマウスを乗せるまでは薄くしておく。
pub(super) fn delete_button(
    id: impl Into<ElementId>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .opacity(0.3)
        .group_hover("record", |style| style.opacity(1.))
        .child(
            Button::new(id)
                .kind(ButtonKind::Subtle)
                .icon(Icon::Dismiss)
                .tooltip("この記録を削除")
                .on_click(on_click),
        )
}
