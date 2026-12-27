//! プレイ履歴。1年分のタイルと、1か月分のカレンダーと、選んだ日の記録。
//! 3つは同じ日を指す。記録が増えても、大きさは変わらない。

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike as _, Local, Months, NaiveDate};
use gpui::{
    App, AppContext as _, Context, Div, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Stateful, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, prelude::FluentBuilder as _, px,
};

use super::forms;
use crate::app::Library;
use crate::domain::{Session, day_of, first_of, format_duration, play_level};
use crate::ui::components::heatmap::{DayPicked, HeatMap, STRENGTH};
use crate::ui::components::layers::show_toast;
use crate::ui::components::{
    Button, ButtonKind, CardShadows, Days, Scroll, Severity, TestId as _, Toast, Turn,
    delete_button, h_flex, hover_day, scroll_area, section, steady, tooltip, v_flex,
};
use crate::ui::icon::Icon;
use crate::ui::theme::{TextRamp as _, theme};

const ROW_HEIGHT: f32 = 36.;
/// 縦に積むときの、選んだ日の見出しと、見せる行の数。多く遊んだ日だけ、中でスクロールする。
const HEADING: f32 = 36.;
const VISIBLE_ROWS: f32 = 3.;
/// カードの縁から中身まで。
const CARD_PADDING: f32 = 21.;
/// これより広ければ、カレンダーと選んだ日の記録を横に並べる。
const SIDE_BY_SIDE: f32 = 600.;

pub struct History {
    library: Entity<Library>,
    game_id: i64,
    /// 新しい順。
    sessions: Vec<Session>,
    /// 日ごとに遊んだ秒数。
    played: BTreeMap<NaiveDate, i64>,
    /// Steamの実績を解除した日。記録が残っていない昔のプレイの手がかりになる。
    achieved: BTreeSet<NaiveDate>,
    selected: NaiveDate,
    /// カレンダーで、マウスが乗っている日。
    hovered: Option<NaiveDate>,
    turn: Turn,
    /// 1年分の、このゲームの記録。
    year: Entity<HeatMap>,
    /// カードの幅。
    width: f32,
    scroll: Scroll,
    shadows: CardShadows,
    _subscriptions: [Subscription; 2],
}

impl History {
    pub fn new(
        library: Entity<Library>,
        game_id: i64,
        shadows: CardShadows,
        cx: &mut Context<Self>,
    ) -> History {
        let today = Local::now().date_naive();
        let year = cx.new(|cx| HeatMap::new("game-year", cx));
        let subscriptions = [
            cx.observe(&library, |this, _, cx| this.reload(cx)),
            cx.subscribe(&year, |this, _, &DayPicked(day), cx| {
                this.show(day, cx);
                cx.notify();
            }),
        ];
        let mut history = History {
            library,
            game_id,
            sessions: Vec::new(),
            played: BTreeMap::new(),
            achieved: BTreeSet::new(),
            selected: today,
            hovered: None,
            turn: Turn::new(today),
            year,
            width: 0.,
            scroll: Scroll::default(),
            shadows,
            _subscriptions: subscriptions,
        };
        history.reload(cx);
        history.load_achievements(cx);
        history
    }

    fn load_achievements(&self, cx: &mut Context<Self>) {
        let days = self.library.read(cx).achievement_days(self.game_id, cx);
        cx.spawn(async move |this, cx| {
            let days = days.await;
            this.update(cx, |this, cx| {
                this.achieved = days;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let id = self.game_id;
        let sessions = self
            .library
            .update(cx, |library, cx| library.sessions(id, cx));
        let Some(sessions) = sessions else {
            return;
        };
        let newest = |sessions: &[Session]| sessions.iter().map(|session| session.id).max();
        // 記録が加わったら、その日を見せる。開いたときは、最後に遊んだ日。
        let added = match newest(&self.sessions) {
            None => sessions.first(),
            known => sessions
                .iter()
                .find(|session| Some(session.id) == newest(&sessions) && known < Some(session.id)),
        };
        if let Some(day) = added.map(|session| day_of(session.started_at)) {
            self.show(day, cx);
        }
        self.played.clear();
        for session in &sessions {
            *self.played.entry(day_of(session.started_at)).or_default() += session.seconds;
        }
        self.sessions = sessions;
        let played = self.played.clone();
        self.year.update(cx, |year, cx| year.set_days(played, cx));
        cx.notify();
    }

    /// カードに使える幅。中の並べ方と、タイルの大きさを決める。
    pub fn fit(&mut self, width: f32) {
        self.width = width;
    }

    fn show(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        self.year.update(cx, |year, cx| year.select(Some(day), cx));
        self.turn.show(day);
        if day != self.selected {
            self.selected = day;
            self.scroll.jump_to(0.);
        }
    }

    /// 遊んでいない月を飛ばして、隣の月へ移るときに選ぶ日。その月で最後に遊んだ日。
    fn neighbor(&self, forward: bool) -> Option<NaiveDate> {
        let month = self.turn.month();
        let next = month + Months::new(1);
        let days = || self.played.keys().chain(&self.achieved).copied();
        if !forward {
            return days().filter(|&day| day < month).max();
        }
        let today = Local::now().date_naive();
        let first = days().chain([today]).filter(|&day| day >= next).min()?;
        let end = first_of(first) + Months::new(1);
        days()
            .filter(|&day| day >= next && day < end)
            .max()
            .or(Some(first))
    }

    fn delete(&mut self, session: &Session, cx: &mut Context<Self>) {
        let (game_id, session) = (self.game_id, session.clone());
        let library = self.library.clone();
        if library.update(cx, |library, cx| library.delete_session(session.id, cx)) {
            let undo = move |_: &mut Window, cx: &mut App| {
                library.update(cx, |library, cx| {
                    library.restore_session(game_id, &session, cx);
                });
            };
            show_toast(
                Toast::new(Severity::Info, "プレイ記録を削除しました").action("元に戻す", undo),
                cx,
            );
        }
    }

    fn render_day(
        &self,
        month: NaiveDate,
        date: NaiveDate,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = theme(cx);
        let future = date > Local::now().date_naive();
        if first_of(date) != month {
            return None;
        }
        let seconds = self.played.get(&date).copied().unwrap_or_default();
        let achieved = self.achieved.contains(&date);
        let strength = STRENGTH[play_level(seconds)];
        let hover = theme.card.blend(theme.control);
        let hint = match (seconds > 0, achieved) {
            (true, _) => Some(format_duration(seconds)),
            (false, true) => Some("実績を解除した日".to_owned()),
            (false, false) => None,
        };
        let day = div()
            .id(date.num_days_from_ce() as usize)
            .test_id(format!("history-{date}"))
            .text_color(match (strength == 1., future) {
                (true, _) => theme.accent_ink,
                (_, true) => theme.text_disabled,
                _ => theme.text,
            })
            .when(strength == 1., |this| this.font_weight(FontWeight::BOLD))
            .when(strength > 0., |this| {
                this.bg(theme.card.blend(theme.accent.opacity(strength)))
            })
            .when(strength == 0. && achieved, |this| {
                this.border_1().border_color(theme.accent_text)
            })
            .when(!future, |this| {
                this.cursor_pointer()
                    .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                        hover_day(&mut this.hovered, date, *inside);
                        cx.notify();
                    }))
                    .when(strength == 0., |this| {
                        this.hover(move |style| style.bg(hover))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.show(date, cx);
                        cx.notify();
                    }))
            })
            .when_some(hint, |this, hint| this.tooltip(tooltip(hint)))
            .child(date.day().to_string());
        Some(day)
    }

    fn render_session(
        &self,
        session: &Session,
        recording: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let entry = session.clone();
        let start = DateTime::from_timestamp(session.started_at, 0).unwrap_or_default();
        let memo = session.memo.clone();
        h_flex()
            .id(("session", session.id as u64))
            .group("record")
            .h(px(ROW_HEIGHT))
            .gap_3()
            .child(
                div()
                    .w(px(40.))
                    .flex_shrink_0()
                    .text_color(theme(cx).text_secondary)
                    .child(start.with_timezone(&Local).format("%H:%M").to_string()),
            )
            .child(
                steady(
                    match recording {
                        true => "記録中".to_owned(),
                        false => format_duration(session.seconds),
                    },
                    "23時間59分",
                )
                .text_right(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme(cx).text_secondary)
                    .child(memo.clone()),
            )
            .when(!memo.is_empty(), |this| this.tooltip(tooltip(memo)))
            .when(!recording, |this| {
                this.child(delete_button(
                    ("delete-session", session.id as u64),
                    cx.listener(move |this, _, _, cx| this.delete(&entry, cx)),
                ))
            })
    }

    fn render_selected(&self, cx: &Context<Self>) -> Div {
        let active = self.library.read(cx).active_session(self.game_id);
        let mut sessions: Vec<&Session> = self
            .sessions
            .iter()
            .filter(|session| day_of(session.started_at) == self.selected)
            .collect();
        sessions.reverse();
        let nothing = match self.achieved.contains(&self.selected) {
            true => "実績を解除した日",
            false => "記録なし",
        };
        let rows = v_flex()
            .pr_3()
            .when(sessions.is_empty(), |this| {
                this.child(
                    h_flex()
                        .h(px(ROW_HEIGHT))
                        .text_color(theme(cx).text_secondary)
                        .child(nothing),
                )
            })
            .children(
                sessions
                    .into_iter()
                    .map(|session| self.render_session(session, active == Some(session.id), cx)),
            );
        let add = Button::new("add-session")
            .kind(ButtonKind::Subtle)
            .icon(Icon::Add)
            .tooltip("この日の記録を追加")
            .on_click(cx.listener(|this, _, window, cx| {
                let (library, day) = (this.library.clone(), this.selected);
                forms::open_session_form(library, this.game_id, day, window, cx);
            }));
        v_flex()
            .child(
                h_flex()
                    .h(px(HEADING))
                    .justify_between()
                    .child(
                        div()
                            .body_strong()
                            .child(self.selected.format("%-m月%-d日").to_string()),
                    )
                    .child(add),
            )
            .child(
                scroll_area("sessions", &self.scroll, rows)
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_h_0(),
            )
    }
}

impl History {
    /// 月の名前と、隣の月へ移るボタンと、その月の日付。
    fn render_month(&self, cx: &Context<Self>) -> Div {
        let step = |id: &'static str, glyph: Icon, label: &'static str, forward: bool| {
            let day = self.neighbor(forward);
            Button::new(id)
                .kind(ButtonKind::Subtle)
                .icon(glyph)
                .tooltip(label)
                .disabled(day.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(day) = day {
                        this.show(day, cx);
                        cx.notify();
                    }
                }))
        };
        let back = step("history-back", Icon::ChevronLeft, "前に遊んだ月", false);
        let next = step("history-next", Icon::ChevronRight, "次に遊んだ月", true);
        let days = self.turn.days(
            Days {
                selected: self.selected,
                hovered: self.hovered,
                filled: false,
            },
            |month, date| self.render_day(month, date, cx),
            cx,
        );
        v_flex()
            .child(
                h_flex()
                    .child(back)
                    .child(div().flex_1().body_strong().child(self.turn.title(cx)))
                    .child(next),
            )
            .child(days)
    }
}

impl Render for History {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inner = self.width - CARD_PADDING * 2.;
        self.year.update(cx, |year, _| year.fit(inner));
        let (seconds, days) = self.year.read(cx).totals();
        let total = h_flex()
            .gap_4()
            .text_color(theme(cx).text_secondary)
            .child(format_duration(seconds))
            .child(format!("{days}日"));
        let month = self.render_month(cx);
        let selected = self.render_selected(cx);
        // 1年を見渡し、日を選ぶと、同じ日が月のカレンダーと記録に出る。
        let detail = match inner >= SIDE_BY_SIDE {
            true => div()
                .flex()
                .gap_8()
                .child(
                    month
                        .flex_shrink_0()
                        .w(px((inner * 0.42).clamp(300., 460.))),
                )
                .child(selected.flex_1().min_w_0()),
            false => v_flex()
                .gap_3()
                .child(month)
                .child(selected.h(px(HEADING + ROW_HEIGHT * VISIBLE_ROWS))),
        };
        section(Icon::History, "プレイ履歴", Some(total), &self.shadows, cx)
            .child(self.year.clone())
            .child(div().h(px(1.)).bg(theme(cx).divider))
            .child(detail)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::data::store::tests::played;
    use crate::domain::now;
    use crate::ui::tests::Ui;

    #[gpui::test]
    async fn opens_on_the_last_played_day_and_skips_empty_months(cx: &mut TestAppContext) {
        const DAY: i64 = 24 * 3600;
        let mut ui = Ui::open(cx, &["A"]).await;
        let library = ui.library_entity();
        library.update(&mut ui.cx, |library, cx| {
            library.prepare(cx, |store| {
                store.add_manual_session(1, &played(now() - 400 * DAY, 600, ""))?;
                store.add_manual_session(1, &played(now() - 100 * DAY, 600, ""))?;
                store.add_manual_session(1, &played(now() - 100 * DAY - 3 * 3600, 600, ""))
            });
        });
        let history = ui.cx.update(|_, cx| {
            cx.new(|cx| History::new(library.clone(), 1, CardShadows::default(), cx))
        });
        let ago = |days: i64| day_of(now() - days * DAY);
        let shown = |ui: &mut Ui| history.read_with(&ui.cx, |history, _| history.selected);
        let step = |ui: &mut Ui, forward: bool| {
            history.update(&mut ui.cx, |history, cx| {
                let day = history.neighbor(forward);
                if let Some(day) = day {
                    history.show(day, cx);
                }
                day.is_some()
            })
        };
        assert_eq!(shown(&mut ui), ago(100));
        assert!(step(&mut ui, false));
        assert_eq!(shown(&mut ui), ago(400));
        assert!(!step(&mut ui, false), "これより前には遊んでいない");
        assert!(step(&mut ui, true));
        assert_eq!(shown(&mut ui), ago(100));
        assert!(step(&mut ui, true), "今月までは進める");
        assert!(!step(&mut ui, true));

        // 記録が加わったら、その日へ移る。
        library.update(&mut ui.cx, |library, cx| {
            library.prepare(cx, |store| {
                store.add_manual_session(1, &played(now() - 200 * DAY, 600, ""))
            });
        });
        ui.cx.run_until_parked();
        assert_eq!(shown(&mut ui), ago(200));
    }
}
