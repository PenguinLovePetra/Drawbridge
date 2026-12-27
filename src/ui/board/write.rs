//! メモとリンクを書いて貼る、または書き直すダイアログ。

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, prelude::FluentBuilder as _, px, rgb,
};

use super::sheet::paper_color;
use crate::app::Library;
use crate::domain::{Paper, Pinned, Scrap, Spot, Subject, link_in};
use crate::ui::components::layers::open_dialog;
use crate::ui::components::{Form, TestId as _, TextInput, field, h_flex, tooltip, v_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::theme;

pub enum Writing {
    Note(Spot),
    Link(Spot),
    Rewrite(Pinned),
}

struct WriteForm {
    library: Entity<Library>,
    subject: Subject,
    writing: Writing,
    input: Entity<TextInput>,
    paper: Paper,
    error: Option<&'static str>,
}

pub fn open_writing(
    library: Entity<Library>,
    subject: Subject,
    writing: Writing,
    window: &mut Window,
    cx: &mut App,
) {
    let (text, paper) = match &writing {
        Writing::Note(_) | Writing::Link(_) => (String::new(), Paper::default()),
        Writing::Rewrite(item) => match &item.scrap {
            Scrap::Photo { caption, .. } => (caption.clone(), Paper::default()),
            Scrap::Link { title, .. } => (title.clone(), Paper::default()),
            Scrap::Note { text, paper } => (text.clone(), *paper),
        },
    };
    let form = cx.new(|cx| {
        let mut form = WriteForm {
            library,
            subject,
            input: cx.new(|cx| TextInput::new("board-text", "中身", window, cx)),
            writing,
            paper,
            error: None,
        };
        let (_, label, hint) = form.field();
        let many = form.is_note();
        form.input = cx.new(|cx| {
            let input = TextInput::new("board-text", label, window, cx)
                .placeholder(hint)
                .initial_text(text);
            if many { input.multiline() } else { input }
        });
        form
    });
    open_dialog(form, window, cx);
}

impl WriteForm {
    fn is_note(&self) -> bool {
        match &self.writing {
            Writing::Note(_) => true,
            Writing::Link(_) => false,
            Writing::Rewrite(item) => matches!(item.scrap, Scrap::Note { .. }),
        }
    }

    /// 入力欄のアイコン、名前、見本。
    fn field(&self) -> (Icon, &'static str, &'static str) {
        match &self.writing {
            Writing::Note(_) => {
                let hint = match self.subject {
                    Subject::Game(_) => "攻略の手順や、気づいたことなど",
                    Subject::Anime(_) => "登場人物や、気になった場面など",
                };
                (Icon::Note, "メモ", hint)
            }
            Writing::Link(_) => (Icon::Link, "URL", "https://"),
            Writing::Rewrite(item) => match &item.scrap {
                Scrap::Photo { .. } => (Icon::Edit, "写真の下に書く文字", ""),
                Scrap::Link { .. } => (Icon::Edit, "名前", ""),
                Scrap::Note { .. } => (Icon::Note, "メモ", ""),
            },
        }
    }

    fn render_papers(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let ring = theme.focus_ring();
        h_flex().gap_2().children(Paper::ALL.map(|paper| {
            let (chosen, ring) = (paper == self.paper, ring.clone());
            let color = u32::from_str_radix(&paper_color(paper)[1..], 16).unwrap_or_default();
            h_flex()
                .id(paper.key())
                .test_id(format!("paper-{}", paper.key()))
                .role(Role::Button)
                .aria_label(paper.label())
                .tab_index(0)
                .cursor_pointer()
                .justify_center()
                .size(px(34.))
                .rounded(px(theme.radius.small))
                .bg(rgb(color))
                .shadow(theme.shadow(if chosen { 10. } else { 3. }))
                .focus_visible(move |style| style.shadow(ring))
                .tooltip(tooltip(paper.label()))
                .when(chosen, |this| {
                    this.child(icon(Icon::Checkmark, 18.).text_color(rgb(0x33302b)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.paper = paper;
                    cx.notify();
                }))
        }))
    }
}

impl Form for WriteForm {
    fn title(&self) -> SharedString {
        match &self.writing {
            Writing::Note(_) => "メモを貼る",
            Writing::Link(_) => "リンクを貼る",
            Writing::Rewrite(item) => match &item.scrap {
                Scrap::Photo { .. } => "写真に書く",
                Scrap::Link { .. } => "リンクの名前",
                Scrap::Note { .. } => "メモを書き直す",
            },
        }
        .into()
    }

    fn submit_label(&self) -> SharedString {
        match &self.writing {
            Writing::Rewrite(_) => "保存",
            _ => "貼る",
        }
        .into()
    }

    fn submit_icon(&self) -> Icon {
        match &self.writing {
            Writing::Rewrite(_) => Icon::Save,
            _ => Icon::Pin,
        }
    }

    fn error(&self) -> Option<SharedString> {
        self.error.map(Into::into)
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.input.focus_handle(cx))
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.input.read(cx).text().to_owned();
        let (subject, paper) = (self.subject, self.paper);
        if self.is_note() && text.trim().is_empty() {
            self.error = Some("メモを入力してください");
            return false;
        }
        self.library.update(cx, |library, cx| match &self.writing {
            Writing::Note(spot) => library.pin_note(subject, *spot, &text, paper, cx),
            Writing::Rewrite(item) => library.rewrite(item, &text, paper, cx),
            Writing::Link(spot) => match link_in(&text) {
                Some(url) => {
                    library.pin_link(subject, *spot, url, cx);
                    true
                }
                None => {
                    self.error = Some("URLは「https://」から入力してください");
                    false
                }
            },
        })
    }
}

impl Render for WriteForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (glyph, label, _) = self.field();
        let papers = self
            .is_note()
            .then(|| field(Icon::Color, "紙の色", self.render_papers(cx), cx));
        v_flex()
            .gap_4()
            .child(field(glyph, label, self.input.clone(), cx))
            .children(papers)
    }
}
