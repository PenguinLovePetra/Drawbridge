//! 1作品の詳細。どこまで見たか、評価、メモ、見た日。

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};

use super::{AnimePage, delete_item, set_status, status_mark, watch};
use crate::app::Library;
use crate::domain::{Anime, Subject, Viewing, WatchStatus, format_date_time};
use crate::ui::PAGE_MARGIN;
use crate::ui::components::layers::open_menu;
use crate::ui::components::motion::{figure, rise};
use crate::ui::components::{
    Anchor, Button, ButtonKind, CardShadows, MenuItem, Rating, Scroll, Select, TestId as _, cover,
    h_flex, page, scroll_area, section, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::memos::Memos;
use crate::ui::theme::{TextRamp as _, theme};

const COVER_WIDTH: f32 = 236.;
/// 見た話数の大きさ。ゲームのプレイ時間と揃える。
const FIGURE: f32 = 44.;

pub struct AnimeDetail {
    library: Entity<Library>,
    page: WeakEntity<AnimePage>,
    id: i64,
    memos: Entity<Memos>,
    viewings: Vec<Viewing>,
    shadows: CardShadows,
    scroll: Scroll,
    viewings_scroll: Scroll,
    _subscription: Subscription,
}

impl AnimeDetail {
    pub fn new(
        library: Entity<Library>,
        page: WeakEntity<AnimePage>,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnimeDetail {
        let shadows = CardShadows::default();
        let memos = cx.new(|cx| {
            let subject = Subject::Anime(id);
            Memos::new(library.clone(), subject, shadows.clone(), window, cx)
        });
        let subscription = cx.observe(&library, |this, _, cx| this.reload(cx));
        let mut detail = AnimeDetail {
            library,
            page,
            id,
            memos,
            viewings: Vec::new(),
            shadows,
            scroll: Scroll::default(),
            viewings_scroll: Scroll::default(),
            _subscription: subscription,
        };
        detail.reload(cx);
        detail
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let id = self.id;
        let viewings = self
            .library
            .update(cx, |library, cx| library.viewings(id, cx));
        if let Some(viewings) = viewings {
            self.viewings = viewings;
        }
        cx.notify();
    }

    fn render_header(&self, anime: &Anime, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = self.page.clone();
        let more = Anchor::default();
        let marker = more.marker();
        h_flex()
            .w_full()
            .gap(px(10.))
            .child(
                Button::new("back")
                    .kind(ButtonKind::Raised)
                    .icon(Icon::ArrowLeft)
                    .tooltip("戻る (Alt+←)")
                    .on_click(move |_, _, cx| {
                        page.update(cx, |page, cx| page.go_back(cx)).ok();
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
                    .child(anime.title.clone()),
            )
            .child(
                div().relative().child(marker).child(
                    Button::new("anime-more")
                        .kind(ButtonKind::Raised)
                        .icon(Icon::More)
                        .tooltip("その他")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let url = this.library.read(cx).anime_url(this.id);
                            let mut items: Vec<MenuItem> = url
                                .map(|url| {
                                    MenuItem::new("AniListで開く")
                                        .icon(Icon::Open)
                                        .on_click(move |_, cx| cx.open_url(&url))
                                })
                                .into_iter()
                                .collect();
                            items.push(delete_item(&this.library, this.id));
                            open_menu(more.bounds(), items, window, cx);
                        })),
                ),
            )
    }

    fn render_summary(&self, anime: &Anime, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let radius = theme(cx).radius.cover;
        let (id, next) = (anime.id, anime.next_episode());
        let picture = cover(anime.cover_path.as_deref(), Some(&anime.title), radius, cx);
        v_flex()
            .flex_shrink_0()
            .w(px(COVER_WIDTH))
            .gap_4()
            .child(
                div()
                    .w_full()
                    .h(px(COVER_WIDTH * 1.5))
                    .rounded(px(radius))
                    .shadow(theme(cx).shadow(30.))
                    .child(picture),
            )
            .child(
                Button::new("watched")
                    .kind(ButtonKind::Accent)
                    .fill()
                    .icon(Icon::Checkmark)
                    .label(match next {
                        Some(next) => format!("第{next}話を見た"),
                        None => "最後まで見ました".to_owned(),
                    })
                    .disabled(next.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(next) = next {
                            watch(&this.library, id, next, cx);
                        }
                    })),
            )
    }

    fn render_count(&self, anime: &Anime, cx: &App) -> impl IntoElement + use<> {
        let secondary = theme(cx).text_secondary;
        let made = [
            (Icon::Calendar, &anime.season),
            (Icon::Building, &anime.studio),
        ];
        let made = made.into_iter().filter(|(_, text)| !text.is_empty());
        let made = made.map(|(glyph, text)| {
            h_flex()
                .gap_2()
                .child(icon(glyph, 16.).text_color(secondary))
                .child(text.clone())
        });
        let total = anime.episodes.map(|episodes| {
            div()
                .pb(px(8.))
                .subtitle()
                .text_color(secondary)
                .child(format!("/ {episodes}話"))
        });
        let unit = if anime.episodes.is_some() { "" } else { "話" };
        v_flex()
            .px_1()
            .child(
                h_flex()
                    .items_end()
                    .child(figure(
                        "episodes",
                        [(i64::from(anime.watched), unit)],
                        FIGURE,
                        cx,
                    ))
                    .children(total),
            )
            .child(h_flex().gap_5().text_color(secondary).children(made))
    }

    fn render_state(&self, anime: &Anime, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, watched) = (anime.id, anime.watched);
        let library = self.library.clone();
        let status = Select::new(
            "anime-status",
            WatchStatus::ALL.map(WatchStatus::label),
            WatchStatus::ALL
                .iter()
                .position(|&status| status == anime.status)
                .unwrap_or_default(),
            move |ix, _, cx| set_status(&library, id, WatchStatus::ALL[ix], cx),
        )
        .width(156.)
        .marks(WatchStatus::ALL.map(|status| status_mark(status, cx)));
        let library = self.library.clone();
        let rating = Rating::new("anime-rating", anime.rating, move |rating, _, cx| {
            library.update(cx, |library, cx| library.rate_anime(id, rating, cx));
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
        let count = h_flex()
            .gap_3()
            .child(self.step("episode-less", Icon::Subtract, watched.checked_sub(1), id))
            .child(anime.count())
            .child(self.step("episode-more", Icon::Add, anime.next_episode(), id));
        self.shadows
            .card(cx)
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(row(Icon::Flag, "ステータス", status.into_any_element()))
            .child(row(Icon::PlayCircle, "話数", count.into_any_element()))
            .child(row(Icon::Star, "評価", rating.into_any_element()))
    }

    /// 話数を1つ変えるボタン。まとめて入れたいときに、カバーの下のボタンより速い。
    fn step(&self, name: &'static str, glyph: Icon, to: Option<u32>, id: i64) -> Button {
        let library = self.library.clone();
        Button::new(name)
            .icon(glyph)
            .disabled(to.is_none())
            .on_click(move |_, _, cx| {
                if let Some(to) = to {
                    watch(&library, id, to, cx);
                }
            })
    }

    /// 1話ずつ見た日。新しい順。
    fn render_viewings(&self, cx: &App) -> impl IntoElement + use<> {
        let secondary = theme(cx).text_secondary;
        let rows = self.viewings.iter().map(|viewing| {
            h_flex()
                .h(px(36.))
                .gap_3()
                .child(format!("第{}話", viewing.episode))
                .child(div().flex_1())
                .child(
                    div()
                        .caption()
                        .text_color(secondary)
                        .child(format_date_time(viewing.watched_at)),
                )
        });
        let list = v_flex()
            .test_id("viewings")
            .pr_3()
            .when(self.viewings.is_empty(), |this| {
                this.child(div().text_color(secondary).child("記録なし"))
            })
            .children(rows);
        section(Icon::History, "視聴履歴", None::<Div>, &self.shadows, cx).child(
            scroll_area("viewings", &self.viewings_scroll, list)
                .flex_1()
                .flex_basis(px(0.))
                .min_h(px(280.)),
        )
    }
}

impl Render for AnimeDetail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(anime) = self.library.read(cx).find_anime(self.id).cloned() else {
            return div().into_any_element();
        };
        let content = div()
            .flex()
            .items_start()
            .gap_6()
            .px(px(PAGE_MARGIN))
            .pb_8()
            .child(self.render_summary(&anime, cx))
            .child(rise(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_4()
                    .child(self.shadows.layer())
                    .child(self.render_count(&anime, cx))
                    .child(self.render_state(&anime, cx))
                    .child(
                        // 幅が足りなければ縦に並ぶ。
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_4()
                            .child(self.memos.clone())
                            .child(self.render_viewings(cx)),
                    ),
                "cards-in",
                80,
            ));
        let header = self.render_header(&anime, cx);
        page("anime-detail", &self.scroll, header, content, cx).into_any_element()
    }
}
