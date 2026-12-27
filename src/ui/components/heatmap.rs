//! 1年分の記録を、1日1枚のタイルで並べたもの。長く遊んだ日ほど濃い。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

use chrono::{Datelike as _, Days, Local, NaiveDate};
use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point, Render, Role,
    SpringConfig, SpringState, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    fill, point, prelude::FluentBuilder as _, px, size,
};

use super::motion::{ease_out, pop_spring};
use super::{Anchor, TestId as _, h_flex, steady, v_flex};
use crate::domain::{LEVELS, format_duration, play_level};
use crate::ui::theme::{TextRamp as _, theme};

/// 段階ごとの、アクセントカラーの濃さ。
pub const STRENGTH: [f32; LEVELS] = [0., 0.24, 0.45, 0.7, 1.];
/// 狭いときは、これより小さくせずに、古い週から省く。
const MIN_PITCH: f32 = 11.;
const MAX_PITCH: f32 = 30.;
/// 曜日を書く、左の幅。
const LABELS: f32 = 26.;
const MONTHS_HEIGHT: f32 = 20.;
/// 左の列から順に現れるときの、1枚分と、最後の列までの遅れ（秒）。
const APPEAR: f32 = 0.32;
const SWEEP: f32 = 0.5;
/// 選んでいる日の、浮いたままの高さ。
const SELECTED: f32 = 0.5;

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
    swell: Rc<RefCell<Swell>>,
}

/// 浮き上がっているタイルの、いまのふくらみ。0が平ら、1がマウスを乗せたとき。
#[derive(Default)]
struct Swell {
    tiles: BTreeMap<NaiveDate, SpringState>,
    /// 動いている間だけ、前に進めた時刻を覚える。
    updated_at: Option<Instant>,
}

impl Swell {
    /// 時間を進めて、まだ動いているかを返す。`raised` は、浮かせる日とその高さ。
    fn advance(
        &mut self,
        raised: &[(NaiveDate, f32)],
        spring: SpringConfig,
        now: Instant,
        still: bool,
    ) -> bool {
        for &(day, _) in raised {
            self.tiles.entry(day).or_default();
        }
        let elapsed = self
            .updated_at
            .map_or(0., |before| now.duration_since(before).as_secs_f32());
        let mut moving = false;
        self.tiles.retain(|day, tile| {
            let target = raised.iter().find(|(raised, _)| raised == day);
            let target = target.map_or(0., |&(_, height)| height);
            *tile = spring.step(*tile, target, elapsed);
            if still || spring.is_settled(*tile, target, 0.01) {
                *tile = SpringState {
                    position: target,
                    velocity: 0.,
                };
                return target > 0.;
            }
            moving = true;
            true
        });
        self.updated_at = moving.then_some(now);
        moving
    }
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
#[derive(Clone, Debug, PartialEq)]
struct Layout {
    pitch: f32,
    /// 列ごとの左端。
    lefts: Vec<f32>,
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
        let first = week_of(end) - Days::new(u64::from(weeks - 1) * 7);
        // タイルの大きさを揃えて余った幅は、月の境目に分けて、右端まで届かせる。
        let turns = |column: u32| {
            let day = first + Days::new(u64::from(column) * 7);
            column > 0 && day.day() <= 7
        };
        let borders = (0..weeks).filter(|&column| turns(column)).count().max(1);
        let spare = room - pitch * weeks as f32;
        let gap = (spare / borders as f32).floor().clamp(0., pitch * 0.5);
        let mut left = LABELS;
        let lefts = (0..weeks)
            .map(|column| {
                left += if turns(column) { gap } else { 0. };
                left += pitch;
                left - pitch
            })
            .collect();
        Layout {
            pitch,
            lefts,
            first,
            weeks,
        }
    }

    /// 右端の列の、右の端。
    fn right(&self) -> f32 {
        self.lefts.last().map_or(LABELS, |left| left + self.pitch)
    }

    fn height(&self) -> f32 {
        MONTHS_HEIGHT + self.pitch * 7.
    }

    fn date(&self, column: u32, row: u32) -> NaiveDate {
        self.first + Days::new(u64::from(column * 7 + row))
    }

    /// 左上から見た位置にある日。
    fn date_at(&self, x: f32, y: f32) -> Option<NaiveDate> {
        let row = (y - MONTHS_HEIGHT) / self.pitch;
        let mut lefts = self.lefts.iter();
        let column = lefts.position(|left| (*left..left + self.pitch).contains(&x))?;
        (0. ..7.)
            .contains(&row)
            .then(|| self.date(column as u32, row as u32))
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
            swell: Rc::default(),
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
            strength => theme.mark.opacity(strength),
        })
    }

    /// 左にマウスの下の日の記録、右に色の見方。
    fn render_caption(&self, layout: &Layout, cx: &App) -> impl IntoElement + use<> {
        let day = self.hovered.map(|day| {
            let text = match self.days.get(&day) {
                Some(&seconds) if seconds > 0 => format_duration(seconds),
                _ => "記録なし".to_owned(),
            };
            h_flex()
                .child(steady(
                    day.format("%Y年%-m月%-d日").to_string(),
                    "2000年12月31日",
                ))
                .child(div().pl_3().child(text))
        });
        let theme = theme(cx);
        let radius = px((theme.radius.small * 0.5).min(3.));
        let steps = HeatMap::colors(cx).map(|color| div().size(px(11.)).rounded(radius).bg(color));
        // 色の見方を、タイルの右端にそろえる。
        h_flex()
            .w(px(layout.right()))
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
        let card = theme.card;
        let shade = theme.shade();
        let marked = theme.scans().then_some((theme.accent, theme.mark));
        let spring = pop_spring(cx);
        let gap = (layout.pitch * 0.18).round().max(2.);
        let radius = px((theme.radius.small * 0.5).min(layout.pitch * 0.25));
        let days = self.days.clone();
        // 選んでいる日も、少し浮いたままにして見分ける。
        let mut raised: Vec<(NaiveDate, f32)> =
            self.hovered.map(|day| (day, 1.)).into_iter().collect();
        raised.extend(
            self.selected
                .filter(|&day| self.hovered != Some(day))
                .map(|day| (day, SELECTED)),
        );
        let (swell, appeared) = (self.swell.clone(), self.appeared);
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
                let still = cx.reduce_motion();
                let mut swell = swell.borrow_mut();
                if swell.advance(&raised, spring, Instant::now(), still) {
                    window.request_animation_frame();
                }
                // 浮いたタイルは隣に重なるので、後からまとめて描く。
                let mut floating = Vec::new();
                let side = layout.pitch - gap;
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
                            px(layout.lefts[column as usize]),
                            px(MONTHS_HEIGHT + row as f32 * layout.pitch),
                        );
                        let tile = Bounds::new(area.origin + corner, size(px(side), px(side)));
                        let tile = tile.inset(px(side * 0.4 * (1. - t)));
                        let color = colors[level];
                        match swell.tiles.get(&day) {
                            Some(lifted) => floating.push((lifted.position, tile, color)),
                            None => {
                                window.paint_quad(fill(tile, color.opacity(t)).corner_radii(radius))
                            }
                        }
                    }
                }
                floating.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (height, tile, color) in floating {
                    // 弾まないスタイルでは、ふくらませずに、選んだ色と枠で示す。
                    if let Some((accent, ink)) = marked {
                        let frame = tile.dilate(px(2. * height.clamp(0., 1.)));
                        let mut face = fill(
                            frame,
                            card.blend(color)
                                .blend(accent.opacity((height * 1.6).clamp(0., 1.))),
                        );
                        face = face.border_widths(px(2.)).border_color(ink);
                        window.paint_quad(face);
                        continue;
                    }
                    let tile = tile.dilate(px(side * 0.32 * height));
                    let radius = radius * (1. + 0.6 * height.max(0.));
                    window.paint_drop_shadows(tile, radius.into(), &shade.at(10. * height.max(0.)));
                    // 薄い色でも、下の影や隣のタイルが透けないようにする。
                    window.paint_quad(fill(tile, card.blend(color)).corner_radii(radius));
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
            .map(|(column, name)| label(name).left(px(layout.lefts[column as usize])));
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
                    .child(self.render_tiles(layout.clone(), cx)),
            )
            .child(self.render_caption(&layout, cx))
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
                    layout.lefts[column as usize] + 0.5 * layout.pitch,
                    MONTHS_HEIGHT + (row + 0.5) * layout.pitch,
                );
                assert_eq!(found, Some(day));
                day = day.succ_opt().unwrap();
            }
            assert_eq!(layout.date_at(0., 40.), None);
        }
    }

    #[test]
    fn tiles_swell_under_the_pointer_and_settle_back() {
        let start = Instant::now();
        let after = |ms| start + std::time::Duration::from_millis(ms);
        let spring = SpringConfig::new(520., 20., 1.);
        let (first, second) = (date(2026, 1, 1), date(2026, 1, 2));
        let mut swell = Swell::default();
        assert!(swell.advance(&[(first, 1.)], spring, start, false));
        assert_eq!(swell.tiles[&first].position, 0., "触れた瞬間には飛ばない");
        assert!(swell.advance(&[(first, 1.)], spring, after(60), false));
        assert!(swell.tiles[&first].position > 0.3);
        assert!(!swell.advance(&[(first, 1.)], spring, after(3000), false));
        // 隣へ移ると、前のタイルは戻りきってから消える。
        assert!(swell.advance(&[(second, 1.)], spring, after(9000), false));
        assert_eq!(swell.tiles[&first].position, 1.);
        assert!(!swell.advance(&[(second, 1.)], spring, after(12000), false));
        assert_eq!(swell.tiles.keys().collect::<Vec<_>>(), [&second]);
        assert!(!swell.advance(&[], spring, after(12010), true));
        assert!(swell.tiles.is_empty());
    }

    #[test]
    fn tiles_reach_the_right_edge() {
        for width in (620..1600).step_by(7) {
            let layout = Layout::new(width as f32, (date(2025, 12, 28), date(2026, 12, 27)));
            assert_eq!(layout.weeks, 53, "{width}");
            let rest = width as f32 - layout.right();
            assert!((0. ..12.).contains(&rest), "{width}: {rest}");
        }
    }

    #[test]
    fn a_narrow_map_keeps_the_newest_weeks() {
        let layout = Layout::new(LABELS + 220., (date(2026, 1, 1), date(2026, 12, 26)));
        assert_eq!((layout.pitch, layout.weeks), (MIN_PITCH, 20));
        assert_eq!(layout.date(19, 6), date(2026, 12, 26));
    }
}
