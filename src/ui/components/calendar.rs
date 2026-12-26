use std::rc::Rc;

use chrono::{Datelike as _, Days, Local, Months, NaiveDate};
use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Context, Div, FocusHandle, Focusable,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

use super::layers::{Dismiss, close_flyout, open_flyout};
use super::motion::turning;
use super::{Anchor, Button, ButtonKind, TestId as _, ValueHandler, h_flex, v_flex};
use crate::domain::first_of;
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

const WEEKDAYS: [&str; 7] = ["日", "月", "火", "水", "木", "金", "土"];
const CELL: f32 = 36.;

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
    first - Days::new(u64::from(first.weekday().num_days_from_sunday()))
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
            "left" => date.checked_sub_days(Days::new(1)),
            "right" => date.checked_add_days(Days::new(1)),
            "up" => date.checked_sub_days(Days::new(7)),
            "down" => date.checked_add_days(Days::new(7)),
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
    fn turn(&self, id: &'static str, draw: impl Fn(NaiveDate) -> Div) -> Div {
        let page = |month| draw(month).absolute().top_0().w_full();
        let Some(from) = self.from else {
            return div().relative().child(page(self.month));
        };
        let side = if self.month > from { 1. } else { -1. };
        let id = |layer: &str| SharedString::from(format!("{id}-{layer}-{}", self.count));
        div()
            .relative()
            .overflow_hidden()
            .child(
                page(from).with_animation(id("out"), turning(), move |this, t| match t < 1. {
                    true => this.left(relative(-side * t)).opacity(1. - t),
                    // めくり終わったら、もう描かない。
                    false => div(),
                }),
            )
            .child(
                page(self.month).with_animation(id("in"), turning(), move |this, t| {
                    this.left(relative(side * (1. - t))).opacity(t)
                }),
            )
    }

    pub fn title(&self) -> Div {
        self.turn("title", |month| {
            div().child(month.format("%Y年%-m月").to_string())
        })
        .h(px(20.))
    }

    /// 曜日と、いつも6週分の日付。月によって高さが変わらない。
    /// `day` は、描いている月の1日と、日付と、その日を入れる枠を受け取る。
    pub fn days(&self, day: impl Fn(NaiveDate, NaiveDate, Div) -> AnyElement, cx: &App) -> Div {
        let cell = || h_flex().flex_1().h(px(CELL)).justify_center();
        let weeks = |month: NaiveDate| {
            let start = first_cell(month);
            v_flex().children((0..6).map(|week| {
                h_flex()
                    .children((0..7).map(|ix| day(month, start + Days::new(week * 7 + ix), cell())))
            }))
        };
        v_flex()
            .child(h_flex().children(WEEKDAYS.map(|name| {
                cell()
                    .caption()
                    .text_color(theme(cx).text_secondary)
                    .child(name)
            })))
            .child(self.turn("days", weeks).h(px(CELL * 6.)))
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
        let day = |month: NaiveDate, date: NaiveDate, cell: Div| {
            let is_selected = date == self.selected;
            let is_today = date == self.today;
            let enabled = date <= self.today;
            let in_month = first_of(date) == month;
            let hover = theme.control;
            cell.id(date.num_days_from_ce() as usize)
                .test_id(format!("day-{date}"))
                .rounded(px(theme.radius.control))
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
                .when(is_selected, |this| this.bg(theme.accent))
                .when(enabled, |this| {
                    this.when(!is_selected, |this| {
                        this.cursor_pointer().hover(move |style| style.bg(hover))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(date, window, cx)))
                })
                .child(date.day().to_string())
                .into_any_element()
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
                    .child(div().flex_1().pl_2().body_strong().child(self.turn.title()))
                    .child(step("previous-month", Icon::ChevronLeft, "前の月", false))
                    .child(step("next-month", Icon::ChevronRight, "次の月", true)),
            )
            .child(self.turn.days(day, cx))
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
