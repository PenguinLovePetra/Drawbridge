//! 1年分の記録を、1日1枚のタイルで並べたもの。長く遊んだ日ほど濃い。

use std::collections::BTreeMap;
use std::time::Instant;

use chrono::{Datelike as _, Days, Local, NaiveDate};
use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point, Render, Role,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, fill, point,
    prelude::FluentBuilder as _, px, size,
};

use crate::domain::{LEVELS, format_duration, play_level};
use crate::ui::components::motion::ease_out;
use crate::ui::components::{Anchor, TestId as _, h_flex, v_flex};
use crate::ui::theme::{TextRamp as _, theme};

/// 段階ごとの、アクセントカラーの濃さ。
pub const STRENGTH: [f32; LEVELS] = [0., 0.24, 0.45, 0.7, 1.];
/// 狭いときは、これより小さくせずに、古い週から省く。
const MIN_PITCH: f32 = 11.;
const MAX_PITCH: f32 = 18.;
/// 曜日を書く、左の幅。
const LABELS: f32 = 26.;
const MONTHS_HEIGHT: f32 = 20.;
/// 左の列から順に現れるときの、1枚分と、最後の列までの遅れ（秒）。
const APPEAR: f32 = 0.32;
const SWEEP: f32 = 0.5;

/// 日が選ばれた。
pub struct DayPicked(pub NaiveDate);

pub struct HeatMap {
    id: &'static str,
    /// 日ごとに遊んだ秒数。
    days: BTreeMap<NaiveDate, i64>,
    /// 見せる範囲の、最初と最後の日。
    range: (NaiveDate, NaiveDate),
    selected: Option<NaiveDate>,
    hovered: Option<NaiveDate>,
    width: f32,
    area: Anchor,
    focus: FocusHandle,
    appeared: Instant,
}

impl EventEmitter<DayPicked> for HeatMap {}

impl Focusable for HeatMap {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// その日を含む週の日曜日。
fn week_of(date: NaiveDate) -> NaiveDate {
    date - Days::new(u64::from(date.weekday().num_days_from_sunday()))
}

/// タイルの並び。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    pitch: f32,
    /// 左端の列の日曜日。
    first: NaiveDate,
    weeks: u32,
}

impl Layout {
    fn new(width: f32, (start, end): (NaiveDate, NaiveDate)) -> Layout {
        let room = width - LABELS;
        let needed = (week_of(end) - week_of(start)).num_weeks() as u32 + 1;
        // 半端な大きさにすると、タイルの縁がにじむ。
        let pitch = (room / needed as f32).clamp(MIN_PITCH, MAX_PITCH).floor();
        let weeks = needed.min((room / pitch) as u32).max(1);
        Layout {
            pitch,
            first: week_of(end) - Days::new(u64::from(weeks - 1) * 7),
            weeks,
        }
    }

    fn height(&self) -> f32 {
        MONTHS_HEIGHT + self.pitch * 7.
    }

    fn date(&self, column: u32, row: u32) -> NaiveDate {
        self.first + Days::new(u64::from(column * 7 + row))
    }

    /// 左上から見た位置にある日。
    fn date_at(&self, x: f32, y: f32) -> Option<NaiveDate> {
        let (column, row) = ((x - LABELS) / self.pitch, (y - MONTHS_HEIGHT) / self.pitch);
        let inside = (0. ..self.weeks as f32).contains(&column) && (0. ..7.).contains(&row);
        inside.then(|| self.date(column as u32, row as u32))
    }

    /// 月の名前と、それを書く列。
    fn months(&self) -> Vec<(u32, String)> {
        (0..self.weeks)
            .filter(|&column| self.date(column, 0).day() <= 7)
            // 右端では、名前がはみ出す。
            .filter(|&column| column + 2 < self.weeks)
            .map(|column| (column, format!("{}月", self.date(column, 0).month())))
            .collect()
    }
}

impl HeatMap {
    /// 今日までの1年を見せる。
    pub fn new(id: &'static str, cx: &mut Context<Self>) -> HeatMap {
        HeatMap {
            id,
            days: BTreeMap::new(),
            range: last_year(),
            selected: None,
            hovered: None,
            width: 0.,
            area: Anchor::default(),
            focus: cx.focus_handle().tab_stop(true),
            appeared: Instant::now(),
        }
    }

    pub fn set_days(&mut self, days: BTreeMap<NaiveDate, i64>, cx: &mut Context<Self>) {
        self.days = days;
        cx.notify();
    }

    /// 見せる範囲を変えると、左から順に現れ直す。
    pub fn set_range(&mut self, range: (NaiveDate, NaiveDate), cx: &mut Context<Self>) {
        self.range = range;
        self.appeared = Instant::now();
        cx.notify();
    }

    pub fn select(&mut self, day: Option<NaiveDate>, cx: &mut Context<Self>) {
        self.selected = day;
        cx.notify();
    }

    /// 使える幅。タイルの大きさを決める。
    pub fn fit(&mut self, width: f32) {
        self.width = width;
    }

    fn layout(&self) -> Layout {
        Layout::new(self.width, self.range)
    }

    fn day_at(&self, position: Point<Pixels>) -> Option<NaiveDate> {
        let at = position - self.area.bounds().origin;
        let day = self.layout().date_at(at.x.as_f32(), at.y.as_f32())?;
        self.contains(day).then_some(day)
    }

    fn contains(&self, day: NaiveDate) -> bool {
        (self.range.0..=self.range.1).contains(&day)
    }

    fn pick(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        self.selected = Some(day);
        cx.emit(DayPicked(day));
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let step = match event.keystroke.key.as_str() {
            "left" => -7,
            "right" => 7,
            "up" => -1,
            "down" => 1,
            _ => return,
        };
        cx.stop_propagation();
        let from = self.selected.unwrap_or(self.range.1);
        let day = from + chrono::Duration::days(step);
        if self.contains(day) && day >= self.layout().first {
            self.pick(day, cx);
        }
    }

    /// 見せている範囲で、遊んだ秒数と日数。
    pub fn totals(&self) -> (i64, usize) {
        let played = self.days.range(self.range.0..=self.range.1);
        played.fold((0, 0), |(total, days), (_, &seconds)| {
            (total + seconds, days + usize::from(seconds > 0))
        })
    }

    /// 1段分の色。遊んでいない日も、場所が分かるように薄く塗る。
    fn colors(cx: &App) -> [Hsla; LEVELS] {
        let theme = theme(cx);
        STRENGTH.map(|strength| match strength {
            0. => theme.control,
            strength => theme.accent.opacity(strength),
        })
    }

    /// 左にマウスの下の日の記録、右に色の見方。
    fn render_caption(&self, layout: Layout, cx: &App) -> impl IntoElement + use<> {
        let day = self.hovered.map(|day| {
            let text = match self.days.get(&day) {
                Some(&seconds) if seconds > 0 => format_duration(seconds),
                _ => "記録なし".to_owned(),
            };
            h_flex()
                .gap_3()
                .child(day.format("%Y年%-m月%-d日").to_string())
                .child(text)
        });
        let theme = theme(cx);
        let radius = px((theme.radius.small * 0.5).min(3.));
        let steps = HeatMap::colors(cx).map(|color| div().size(px(11.)).rounded(radius).bg(color));
        // 色の見方を、タイルの右端にそろえる。
        h_flex()
            .w(px(LABELS + layout.weeks as f32 * layout.pitch))
            .pl(px(LABELS))
            .caption()
            .text_color(theme.text_secondary)
            .children(day)
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap(px(3.))
                    .child(div().pr_1().child("短い"))
                    .children(steps)
                    .child(div().pl_1().child("長い")),
            )
    }

    fn render_tiles(&self, layout: Layout, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let (start, end) = self.range;
        let colors = HeatMap::colors(cx);
        // 面の色を下に敷いて、薄い色が影やほかの色と混ざらないようにする。
        let (card, frame) = (theme.card, theme.text);
        let gap = (layout.pitch * 0.18).round().max(2.);
        let radius = px((theme.radius.small * 0.5).min(layout.pitch * 0.25));
        let days = self.days.clone();
        let (hovered, selected, appeared) = (self.hovered, self.selected, self.appeared);
        canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                let elapsed = match cx.reduce_motion() {
                    true => f32::MAX,
                    false => appeared.elapsed().as_secs_f32(),
                };
                if elapsed < SWEEP + APPEAR {
                    window.request_animation_frame();
                }
                for column in 0..layout.weeks {
                    let delay = SWEEP * column as f32 / layout.weeks as f32;
                    let t = ease_out(((elapsed - delay) / APPEAR).clamp(0., 1.));
                    if t == 0. {
                        break;
                    }
                    for row in 0..7 {
                        let day = layout.date(column, row);
                        if day < start || day > end {
                            continue;
                        }
                        let level = play_level(days.get(&day).copied().unwrap_or_default());
                        let corner = point(
                            px(LABELS + column as f32 * layout.pitch),
                            px(MONTHS_HEIGHT + row as f32 * layout.pitch),
                        );
                        let side = layout.pitch - gap;
                        let tile = Bounds::new(area.origin + corner, size(px(side), px(side)));
                        let tile = tile.inset(px(side * 0.4 * (1. - t)));
                        if selected == Some(day) || hovered == Some(day) {
                            let edge = fill(tile.dilate(px(2.)), frame);
                            window.paint_quad(edge.corner_radii(radius + px(2.)));
                            let inner = fill(tile.dilate(px(0.5)), card);
                            window.paint_quad(inner.corner_radii(radius));
                        }
                        let color = colors[level];
                        window.paint_quad(fill(tile, color.opacity(t)).corner_radii(radius));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// 今日までの1年。
pub fn last_year() -> (NaiveDate, NaiveDate) {
    let today = Local::now().date_naive();
    (week_of(today) - Days::new(52 * 7), today)
}

impl Render for HeatMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = self.layout();
        let theme = theme(cx);
        let ring = theme.focus_ring();
        let label = |text: String| {
            div()
                .absolute()
                .text_size(px(11.))
                .line_height(px(14.))
                .whitespace_nowrap()
                .text_color(theme.text_secondary)
                .child(text)
        };
        let months = layout
            .months()
            .into_iter()
            .map(|(column, name)| label(name).left(px(LABELS + column as f32 * layout.pitch)));
        let weekdays = [(1, "月"), (3, "水"), (5, "金")].map(|(row, name)| {
            let top = MONTHS_HEIGHT + row as f32 * layout.pitch + (layout.pitch - 16.) / 2.;
            label(name.to_owned()).top(px(top))
        });
        let focused = self.focus.is_focused(window) && window.last_input_was_keyboard();
        v_flex()
            .gap_2()
            .child(
                div()
                    .id(self.id)
                    .test_id(self.id)
                    .role(Role::Group)
                    .aria_label("1年分のプレイ記録。矢印キーで日を選べます")
                    .track_focus(&self.focus)
                    .tab_index(0)
                    .on_key_down(cx.listener(Self::on_key))
                    .relative()
                    .w_full()
                    .h(px(layout.height()))
                    .when(focused, |this| {
                        this.rounded(px(theme.radius.small)).shadow(ring)
                    })
                    .when(self.hovered.is_some(), |this| this.cursor_pointer())
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let day = this.day_at(event.position);
                        if this.hovered != day {
                            this.hovered = day;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                        if !inside {
                            this.hovered = None;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                        if let Some(day) = this.day_at(event.position()) {
                            this.pick(day, cx);
                        }
                    }))
                    .child(self.area.marker())
                    .children(months)
                    .children(weekdays)
                    .child(self.render_tiles(layout, cx)),
            )
            .child(self.render_caption(layout, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_whole_year_fits_and_every_day_has_its_place() {
        for year in 2024..2036 {
            let range = (date(year, 1, 1), date(year, 12, 31));
            let layout = Layout::new(LABELS + 54. * 13., range);
            assert_eq!(layout.pitch, 13.);
            assert!(layout.first <= range.0);
            let mut day = range.0;
            while day <= range.1 {
                let from_first = (day - layout.first).num_days() as f32;
                let (column, row) = ((from_first / 7.).floor(), from_first % 7.);
                let found = layout.date_at(
                    LABELS + (column + 0.5) * layout.pitch,
                    MONTHS_HEIGHT + (row + 0.5) * layout.pitch,
                );
                assert_eq!(found, Some(day));
                day = day.succ_opt().unwrap();
            }
            assert_eq!(layout.date_at(0., 40.), None);
        }
    }

    #[test]
    fn a_narrow_map_keeps_the_newest_weeks() {
        let layout = Layout::new(LABELS + 220., (date(2026, 1, 1), date(2026, 12, 26)));
        assert_eq!((layout.pitch, layout.weeks), (MIN_PITCH, 20));
        assert_eq!(layout.date(19, 6), date(2026, 12, 26));
    }
}
