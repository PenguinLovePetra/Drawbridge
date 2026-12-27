use std::rc::Rc;

use chrono::{Datelike as _, Local, Months, NaiveDate};
use gpui::{
    AnimationExt as _, App, AppContext as _, Bounds, Context, Div, FocusHandle, Focusable,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    Render, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
    point, prelude::FluentBuilder as _, px, relative, size,
};

use super::layers::{Dismiss, close_flyout, open_flyout};
use super::motion::{Glider, pop, turning};
use super::{Anchor, Button, ButtonKind, TestId as _, ValueHandler, h_flex, steady, v_flex};
use crate::domain::first_of;
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

const WEEKDAYS: [&str; 7] = ["日", "月", "火", "水", "木", "金", "土"];
const CELL: f32 = 36.;
/// 日付の丸。
const FACE: f32 = 32.;
/// 選んだ日の印と、日付の丸との間。
const RING_GAP: f32 = 3.;

/// 日付を示すボタン。押すとカレンダーが開く。未来の日は選べない。
pub fn date_button(
    id: &'static str,
    date: NaiveDate,
    on_pick: impl Fn(NaiveDate, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let anchor = Anchor::default();
    let on_pick: ValueHandler<NaiveDate> = Rc::new(on_pick);
    div().relative().child(anchor.marker()).child(
        Button::new(id)
            .fill()
            .label(date.format("%Y/%m/%d").to_string())
            .trailing(icon(Icon::Calendar, 16.).text_color(theme(cx).text_secondary))
            .on_click(move |_, window, cx| {
                let calendar = cx.new(|cx| Calendar {
                    selected: date,
                    today: Local::now().date_naive(),
                    on_pick: on_pick.clone(),
                    turn: Turn::new(date),
                    hovered: None,
                    focus: cx.focus_handle(),
                });
                open_flyout(calendar, anchor.bounds(), window, cx);
            }),
    )
}

struct Calendar {
    selected: NaiveDate,
    today: NaiveDate,
    on_pick: ValueHandler<NaiveDate>,
    turn: Turn,
    hovered: Option<NaiveDate>,
    focus: FocusHandle,
}

impl Focusable for Calendar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// その月の1日を含む週の日曜日。
fn first_cell(month: NaiveDate) -> NaiveDate {
    let first = first_of(month);
    first - chrono::Days::new(u64::from(first.weekday().num_days_from_sunday()))
}

impl Calendar {
    fn select(&mut self, date: Option<NaiveDate>, cx: &mut Context<Self>) {
        if let Some(date) = date {
            let date = date.min(self.today);
            self.selected = date;
            self.turn.show(date);
            cx.notify();
        }
    }

    fn pick(&mut self, date: NaiveDate, window: &mut Window, cx: &mut Context<Self>) {
        let on_pick = self.on_pick.clone();
        close_flyout(window, cx);
        window.defer(cx, move |window, cx| on_pick(date, window, cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let date = self.selected;
        let next = match event.keystroke.key.as_str() {
            "left" => date.checked_sub_days(chrono::Days::new(1)),
            "right" => date.checked_add_days(chrono::Days::new(1)),
            "up" => date.checked_sub_days(chrono::Days::new(7)),
            "down" => date.checked_add_days(chrono::Days::new(7)),
            "pageup" => date.checked_sub_months(Months::new(1)),
            "pagedown" => date.checked_add_months(Months::new(1)),
            "enter" | "space" if self.focus.is_focused(window) => {
                return self.pick(date, window, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        self.select(next, cx);
    }
}

/// カレンダーの中で、目立たせる日。
pub struct Days {
    pub selected: NaiveDate,
    /// マウスが乗っている日。
    pub hovered: Option<NaiveDate>,
    /// 選んだ日を、縁取る代わりに塗る。
    pub filled: bool,
}

fn face_radius(cx: &App) -> f32 {
    theme(cx).radius.pill.min(FACE / 2.)
}

/// 乗せるとふくらんで浮く、日付の丸。
fn swelling(face: Stateful<Div>, date: NaiveDate, hovered: bool, cx: &App) -> impl IntoElement {
    const SWELL: f32 = 7.;
    let (radius, shade) = (face_radius(cx), theme(cx).shade());
    let framed = theme(cx).scans().then_some(theme(cx).mark);
    let target = if hovered { 1. } else { 0. };
    face.flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .with_spring(
            ("swell", date.num_days_from_ce() as usize),
            pop(cx).with_epsilon(0.01).to(target),
            move |this, swell| {
                // 弾まないスタイルでは、大きさを変えずに枠で囲む。
                if let Some(color) = framed {
                    return this
                        .size(px(FACE))
                        .rounded(px(radius))
                        .text_size(px(14.))
                        .when(swell > 0.05, |this| {
                            this.border_2().border_color(color.opacity(swell.min(1.)))
                        });
                }
                let side = FACE + SWELL * swell;
                this.size(px(side))
                    .rounded(px(radius * side / FACE))
                    .text_size(px(14. + 2. * swell))
                    .when(swell > 0.05, |this| this.shadow(shade.at(9. * swell)))
            },
        )
}

/// 見ている月。変えると、前の月が押し出され、進んだ側から新しい月が入ってくる。
pub struct Turn {
    month: NaiveDate,
    /// 直前に見ていた月。
    from: Option<NaiveDate>,
    /// めくった回数。動きを見分けるために数える。
    count: usize,
}

impl Turn {
    pub fn new(date: NaiveDate) -> Turn {
        Turn {
            month: first_of(date),
            from: None,
            count: 0,
        }
    }

    /// 見ている月の1日。
    pub fn month(&self) -> NaiveDate {
        self.month
    }

    /// `date` のある月を見せる。
    pub fn show(&mut self, date: NaiveDate) {
        let month = first_of(date);
        if month != self.month {
            self.from = Some(self.month);
            self.month = month;
            self.count += 1;
        }
    }

    /// 前と新しい月の中身を、同じ場所に重ねてめくる。`draw` は、1か月分を描く。
    /// 弾まないスタイルでは、少しだけ横へ滑らせて、すばやく差し替える。
    fn turn(&self, id: &'static str, draw: impl Fn(NaiveDate) -> Div, cx: &App) -> Div {
        let page = |month| draw(month).absolute().top_0().w_full();
        let Some(from) = self.from else {
            return div().relative().child(page(self.month));
        };
        let scans = theme(cx).scans();
        let reach = if scans { 0.12 } else { 1. };
        let side = if self.month > from { reach } else { -reach };
        let fade = if scans { 3. } else { 1. };
        let id = |layer: &str| SharedString::from(format!("{id}-{layer}-{}", self.count));
        div()
            .relative()
            .overflow_hidden()
            .child(
                page(from).with_animation(id("out"), turning(cx), move |this, t| match t < 1. {
                    true => this
                        .left(relative(-side * t))
                        .opacity((1. - t * fade).max(0.)),
                    // めくり終わったら、もう描かない。
                    false => div(),
                }),
            )
            .child(
                page(self.month).with_animation(id("in"), turning(cx), move |this, t| {
                    this.left(relative(side * (1. - t))).opacity(t)
                }),
            )
    }

    pub fn title(&self, cx: &App) -> Div {
        let title = |month: NaiveDate| {
            // 月の桁が変わっても、年と「月」は動かない。
            h_flex()
                .justify_center()
                .child(month.format("%Y年").to_string())
                .child(steady(month.format("%-m月").to_string(), "12月").text_right())
        };
        self.turn("title", title, cx).h(px(20.))
    }

    /// 曜日と、いつも6週分の日付。月によって高さが変わらない。
    /// `day` は、描いている月の1日と、日付を受け取って、その日の丸を返す。
    pub fn days(
        &self,
        days: Days,
        day: impl Fn(NaiveDate, NaiveDate) -> Option<Stateful<Div>>,
        cx: &App,
    ) -> Div {
        let Days {
            selected,
            hovered,
            filled,
        } = days;
        let cell = || h_flex().flex_1().h(px(CELL)).justify_center();
        let weeks = |month: NaiveDate| {
            let start = first_cell(month);
            v_flex().children((0..6).map(|week| {
                h_flex().children((0..7).map(|ix| {
                    let date = start + chrono::Days::new(week * 7 + ix);
                    let face = day(month, date);
                    cell()
                        .children(face.map(|face| swelling(face, date, hovered == Some(date), cx)))
                }))
            }))
        };
        // 選んだ日の印は、前に選んでいた日から滑ってくる。
        let marker = (first_of(selected) == self.month).then(|| {
            let days = (selected - first_cell(self.month)).num_days() as f32;
            let (row, column) = ((days / 7.).floor(), days % 7.);
            let (theme, gap) = (theme(cx), if filled { 0. } else { RING_GAP });
            let side = FACE + gap * 2.;
            let place = move |area: Bounds<Pixels>| {
                let width = area.size.width / 7.;
                let center = point(width * (column + 0.5), px(CELL * (row + 0.5)));
                let corner = area.origin + center - point(px(side / 2.), px(side / 2.));
                Bounds::new(corner, size(px(side), px(side)))
            };
            let marker = Glider::to("selected-day", place, theme.accent);
            let marker = marker.rounded(face_radius(cx) + gap);
            if filled { marker } else { marker.ring() }
        });
        let (under, over) = if filled {
            (marker, None)
        } else {
            (None, marker)
        };
        v_flex()
            .child(h_flex().children(WEEKDAYS.map(|name| {
                cell()
                    .caption()
                    .text_color(theme(cx).text_secondary)
                    .child(name)
            })))
            .child(
                div()
                    .relative()
                    .children(under)
                    .child(self.turn("days", weeks, cx).h(px(CELL * 6.)))
                    .children(over),
            )
    }
}

/// 隣の日へ移ったときは、隣に乗った知らせが先に届くことがある。
pub fn hover_day(hovered: &mut Option<NaiveDate>, date: NaiveDate, inside: bool) {
    match inside {
        true => *hovered = Some(date),
        false => *hovered = hovered.filter(|&hovered| hovered != date),
    }
}

impl Render for Calendar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let is_last_month = (self.selected.year(), self.selected.month())
            == (self.today.year(), self.today.month());
        let step = |id: &'static str, glyph: Icon, label: &'static str, forward: bool| {
            Button::new(id)
                .kind(ButtonKind::Subtle)
                .icon(glyph)
                .tooltip(label)
                .disabled(forward && is_last_month)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = match forward {
                        true => this.selected.checked_add_months(Months::new(1)),
                        false => this.selected.checked_sub_months(Months::new(1)),
                    };
                    this.select(next, cx);
                }))
        };
        let day = |month: NaiveDate, date: NaiveDate| {
            let is_selected = date == self.selected;
            let is_today = date == self.today;
            let enabled = date <= self.today;
            let in_month = first_of(date) == month;
            let hover = theme.flyout.blend(theme.control);
            let day = div()
                .id(date.num_days_from_ce() as usize)
                .test_id(format!("day-{date}"))
                .text_color(match (is_selected, enabled, in_month) {
                    (true, ..) => theme.accent_ink,
                    (_, false, _) => theme.text_disabled,
                    (_, _, true) if is_today => theme.accent_text,
                    (_, _, true) => theme.text,
                    (_, _, false) => theme.text_secondary,
                })
                .when(is_today || is_selected, |this| {
                    this.font_weight(FontWeight::BOLD)
                })
                .when(enabled, |this| {
                    this.cursor_pointer()
                        .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                            hover_day(&mut this.hovered, date, *inside);
                            cx.notify();
                        }))
                        .when(!is_selected, |this| {
                            this.hover(move |style| style.bg(hover))
                        })
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.pick(date, window, cx)),
                        )
                })
                .child(date.day().to_string());
            Some(day)
        };
        let days = Days {
            selected: self.selected,
            hovered: self.hovered,
            filled: true,
        };
        v_flex()
            .id("calendar")
            .key_context("Flyout Calendar")
            .track_focus(&self.focus)
            .on_action(|_: &Dismiss, window, cx| close_flyout(window, cx))
            .on_key_down(cx.listener(Self::on_key))
            .w(px(CELL * 7. + 32.))
            .p_4()
            .child(
                h_flex()
                    .pb_2()
                    .child(step("previous-month", Icon::ChevronLeft, "前の月", false))
                    .child(div().flex_1().body_strong().child(self.turn.title(cx)))
                    .child(step("next-month", Icon::ChevronRight, "次の月", true)),
            )
            .child(self.turn.days(days, day, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_starts_on_the_sunday_before_the_first() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(first_cell(date(2026, 12, 26)), date(2026, 11, 29));
        // 1日が日曜日の月。
        assert_eq!(first_cell(date(2026, 11, 1)), date(2026, 11, 1));
    }
}
