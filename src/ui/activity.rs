//! 棚にあるものすべての、日ごとの記録。1年を見渡して、選んだ日に遊んだゲームや、見たアニメを見せる。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use chrono::{Datelike as _, Local, NaiveDate};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::app::Library;
use crate::domain::{Activity, duration_parts, format_duration};
use crate::ui::components::heatmap::{DayPicked, HeatMap, last_year};
use crate::ui::components::motion::figure;
use crate::ui::components::{
    Anchor, Button, ButtonKind, CardShadows, Mark, Scroll, Select, TestId as _, cover, h_flex,
    page, scroll_area, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};
use crate::ui::{content_width, page_margin};

const ROW_HEIGHT: f32 = 58.;
/// 選んだ日に、少なくともこれだけは見せる。ウィンドウが高ければ、その分だけ伸びる。
const VISIBLE_ROWS: f32 = 4.;
/// これより広ければ、選んだ日の記録を右に並べる。
const SIDE_BY_SIDE: f32 = 1500.;
const DAY_WIDTH: f32 = 440.;
const GAP: f32 = 16.;
const PADDING: f32 = 20.;

/// 項目を開く処理。idと、カバーのあった場所を受け取る。
type Open = Rc<dyn Fn(i64, Bounds<Pixels>, &mut Window, &mut App)>;

type Back = Rc<dyn Fn(&mut Window, &mut App)>;
/// 題名とカバー。
type Item = (SharedString, Option<PathBuf>);

/// 何の記録を見せるか。
pub struct Shelf {
    pub title: &'static str,
    pub icon: Icon,
    pub read: fn(&Library, &mut Context<Library>) -> Option<Activity>,
    pub find: fn(&Library, i64) -> Option<Item>,
    pub open: Open,
    pub back: Back,
}

pub struct ActivityView {
    library: Entity<Library>,
    shelf: Shelf,
    activity: Activity,
    /// 日ごとに遊んだ秒数。
    days: BTreeMap<NaiveDate, i64>,
    /// 見ている年。`None` なら、今日までの1年。
    year: Option<i32>,
    map: Entity<HeatMap>,
    selected: NaiveDate,
    scroll: Scroll,
    games_scroll: Scroll,
    shadows: CardShadows,
    _subscriptions: [Subscription; 2],
}

fn range_of(year: Option<i32>) -> (NaiveDate, NaiveDate) {
    let whole = year.and_then(|year| {
        Some((
            NaiveDate::from_ymd_opt(year, 1, 1)?,
            NaiveDate::from_ymd_opt(year, 12, 31)?,
        ))
    });
    whole.unwrap_or_else(last_year)
}

impl ActivityView {
    pub fn new(library: Entity<Library>, shelf: Shelf, cx: &mut Context<Self>) -> ActivityView {
        let map = cx.new(|cx| HeatMap::new("year", cx));
        let subscriptions = [
            cx.observe(&library, |this, _, cx| this.reload(cx)),
            cx.subscribe(&map, |this, _, &DayPicked(day), cx| {
                this.selected = day;
                this.games_scroll.jump_to(0.);
                cx.notify();
            }),
        ];
        let mut view = ActivityView {
            library,
            shelf,
            activity: Activity::default(),
            days: BTreeMap::new(),
            year: None,
            map,
            selected: Local::now().date_naive(),
            scroll: Scroll::default(),
            games_scroll: Scroll::default(),
            shadows: CardShadows::default(),
            _subscriptions: subscriptions,
        };
        view.reload(cx);
        view.select_last_played(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let read = self.shelf.read;
        let activity = self.library.update(cx, |library, cx| read(library, cx));
        if let Some(activity) = activity {
            self.days = activity.seconds_by_day();
            self.activity = activity;
            let days = self.days.clone();
            self.map.update(cx, |map, cx| map.set_days(days, cx));
        }
        cx.notify();
    }

    /// 見ている範囲で、最後に遊んだ日。
    fn select_last_played(&mut self, cx: &mut Context<Self>) {
        let (start, end) = range_of(self.year);
        let last = self.days.range(start..=end).next_back();
        self.selected = last.map_or(end, |(&day, _)| day);
        let selected = self.selected;
        self.map
            .update(cx, |map, cx| map.select(Some(selected), cx));
        self.games_scroll.jump_to(0.);
    }

    fn show_year(&mut self, year: Option<i32>, cx: &mut Context<Self>) {
        self.year = year;
        self.map
            .update(cx, |map, cx| map.set_range(range_of(year), cx));
        self.select_last_played(cx);
        cx.notify();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let back = self.shelf.back.clone();
        h_flex()
            .w_full()
            .gap(px(10.))
            .child(
                Button::new("back")
                    .kind(ButtonKind::Raised)
                    .icon(Icon::ArrowLeft)
                    .tooltip("戻る (Alt+←)")
                    .on_click(move |_, window, cx| back(window, cx)),
            )
            .child(
                div()
                    .font(theme(cx).display.clone())
                    .title()
                    .pl_1()
                    .child(self.shelf.title),
            )
    }

    fn render_year(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let (seconds, days) = self.map.read(cx).totals();
        // 今年は、記録がなくても選べる。
        let mut years: Vec<Option<i32>> = self.activity.years().into_iter().map(Some).collect();
        let this_year = Some(Local::now().year());
        if years.first() != Some(&this_year) {
            years.insert(0, this_year);
        }
        years.insert(0, None);
        let view = cx.entity();
        let select = Select::new(
            "activity-year",
            years.iter().map(|year| match year {
                Some(year) => SharedString::from(format!("{year}年")),
                None => "直近1年".into(),
            }),
            years
                .iter()
                .position(|&year| year == self.year)
                .unwrap_or_default(),
            {
                let years = years.clone();
                move |ix, _, cx| view.update(cx, |this, cx| this.show_year(years[ix], cx))
            },
        )
        .marks(
            years
                .iter()
                .map(|_| Mark::Icon(Icon::Calendar, theme(cx).text_secondary)),
        )
        .width(140.);
        self.map
            .update(cx, |map, _| map.fit(width - PADDING * 2. - 2.));
        let secondary = theme(cx).text_secondary;
        let total = |glyph: Icon, id: &'static str, parts: Vec<(i64, &'static str)>| {
            h_flex()
                .gap_3()
                .child(icon(glyph, 22.).text_color(secondary))
                .child(figure(id, parts, 30., cx))
        };
        self.shadows
            .card(cx)
            .p(px(PADDING))
            .flex()
            .flex_col()
            .gap_4()
            .child(
                h_flex()
                    .gap_8()
                    .child(
                        // 年を変えて桁が増えても、隣の日数が動かないようにする。
                        total(Icon::Clock, "year-time", duration_parts(seconds))
                            .when(width >= 640., |this| this.min_w(px(232.))),
                    )
                    .child(total(
                        Icon::Calendar,
                        "year-days",
                        vec![(days as i64, "日")],
                    ))
                    .child(div().flex_1())
                    .child(select),
            )
            .child(self.map.clone())
    }

    fn render_item(
        &self,
        id: i64,
        title: SharedString,
        path: Option<&Path>,
        seconds: i64,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        let (hover, pressed, ring) = (theme.control, theme.control_hover, theme.focus_ring());
        let place = Anchor::default();
        let (source, open) = (place.clone(), self.shelf.open.clone());
        h_flex()
            .id(("played", id as u64))
            .test_id(format!("played-{id}"))
            .role(Role::Button)
            .aria_label(title.clone())
            .tab_index(0)
            .cursor_pointer()
            .h(px(ROW_HEIGHT))
            .px_2()
            .gap_3()
            .rounded(px(theme.radius.control))
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .focus_visible(move |style| style.shadow(ring))
            .on_click(move |_, window, cx| open(id, source.bounds(), window, cx))
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(32.))
                    .h(px(48.))
                    .child(place.marker())
                    .child(cover(path, None, theme.radius.small.min(6.), cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(theme.text_secondary)
                    .child(format_duration(seconds)),
            )
            .into_any_element()
    }

    fn render_day(&self, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let played = self.activity.games_on(self.selected);
        let rows: Vec<AnyElement> = played
            .into_iter()
            .filter_map(|(id, seconds)| {
                let (title, path) = (self.shelf.find)(library, id)?;
                Some(self.render_item(id, title, path.as_deref(), seconds, cx))
            })
            .collect();
        let empty = rows.is_empty();
        let secondary = theme(cx).text_secondary;
        let rows = v_flex()
            .pr_3()
            .when(empty, |this| {
                this.child(
                    h_flex()
                        .h(px(ROW_HEIGHT))
                        .px_2()
                        .text_color(secondary)
                        .child("記録なし"),
                )
            })
            .children(rows);
        self.shadows
            .card(cx)
            .p(px(PADDING))
            .flex()
            .flex_col()
            .child(
                h_flex()
                    .gap_2()
                    .pb_2()
                    .px_2()
                    .body_strong()
                    .child(icon(self.shelf.icon, 18.).text_color(secondary))
                    .child(day_title(self.selected)),
            )
            .child(
                scroll_area("played-games", &self.games_scroll, rows)
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_h(px(ROW_HEIGHT * VISIBLE_ROWS)),
            )
    }
}

fn day_title(day: NaiveDate) -> String {
    day.format("%Y年%-m月%-d日").to_string()
}

impl Render for ActivityView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = content_width(window);
        let beside = width >= SIDE_BY_SIDE;
        let content = div()
            .flex()
            .relative()
            .gap(px(GAP))
            .px(px(page_margin(window)))
            .pb_8()
            .child(self.shadows.layer());
        let content = match beside {
            true => {
                let year = self.render_year(width - DAY_WIDTH - GAP, cx);
                let day = self.render_day(cx).flex_shrink_0().w(px(DAY_WIDTH));
                content.child(year.flex_1().min_w_0()).child(day)
            }
            false => {
                let year = self.render_year(width, cx);
                content
                    .flex_col()
                    .flex_1()
                    .child(year)
                    .child(self.render_day(cx).flex_1())
            }
        };
        let header = self.render_header(cx);
        page(
            "activity-page",
            &self.scroll,
            header,
            content,
            window,
            cx as &App,
        )
    }
}
