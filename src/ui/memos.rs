//! 日付の付いたメモを書いて、並べておくカード。

use gpui::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::components::layers::show_toast;
use super::components::{
    Button, CardShadows, Scroll, Severity, TextInput, Toast, delete_button, h_flex, scroll_area,
    section, v_flex,
};
use super::icon::Icon;
use super::theme::{TextRamp as _, theme};
use crate::app::Library;
use crate::domain::{Memo, Subject, format_date_time};

pub struct Memos {
    library: Entity<Library>,
    subject: Subject,
    input: Entity<TextInput>,
    memos: Vec<Memo>,
    shadows: CardShadows,
    scroll: Scroll,
    _subscription: Subscription,
}

impl Memos {
    pub fn new(
        library: Entity<Library>,
        subject: Subject,
        shadows: CardShadows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Memos {
        let hint = match subject {
            Subject::Game(_) => "どこまで進んだか、次にやることなど",
            Subject::Anime(_) => "感想や、気になったことなど",
        };
        let input = cx.new(|cx| {
            TextInput::new("memo", "メモ", window, cx)
                .placeholder(hint)
                .multiline()
        });
        let subscription = cx.observe(&library, |this, _, cx| this.reload(cx));
        // 書き始めたら、保存するボタンを出す。
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let mut memos = Memos {
            library,
            subject,
            input,
            memos: Vec::new(),
            shadows,
            scroll: Scroll::default(),
            _subscription: subscription,
        };
        memos.reload(cx);
        memos
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let subject = self.subject;
        let memos = self
            .library
            .update(cx, |library, cx| library.memos(subject, cx));
        if let Some(memos) = memos {
            self.memos = memos;
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_owned();
        let subject = self.subject;
        let saved = self
            .library
            .update(cx, |library, cx| library.add_memo(subject, &text, cx));
        if saved {
            self.input.update(cx, |input, cx| input.set_text("", cx));
            self.scroll.jump_to(0.);
        }
    }

    fn delete(&mut self, memo: &Memo, cx: &mut Context<Self>) {
        let (subject, memo) = (self.subject, memo.clone());
        let library = self.library.clone();
        if library.update(cx, |library, cx| library.delete_memo(subject, memo.id, cx)) {
            let undo = move |_: &mut Window, cx: &mut App| {
                library.update(cx, |library, cx| library.restore_memo(subject, &memo, cx));
            };
            show_toast(
                Toast::new(Severity::Info, "メモを削除しました").action("元に戻す", undo),
                cx,
            );
        }
    }
}

impl Render for Memos {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let secondary = theme(cx).text_secondary;
        let empty = self.input.read(cx).text().trim().is_empty();
        let memos = v_flex().pr_3().children(self.memos.iter().map(|memo| {
            let entry = memo.clone();
            v_flex()
                .group("record")
                .pb_3()
                .child(
                    h_flex()
                        .gap_3()
                        .caption()
                        .text_color(secondary)
                        .child(format_date_time(memo.created_at))
                        .child(div().flex_1())
                        .child(delete_button(
                            ("delete-log", memo.id as u64),
                            cx.listener(move |this, _, _, cx| this.delete(&entry, cx)),
                        )),
                )
                .child(div().pr_8().child(memo.text.clone()))
        }));
        section(Icon::Note, "メモ", None::<Div>, &self.shadows, cx)
            .child(self.input.clone())
            // 書き始めるまでは、保存するものがない。
            .when(!empty, |this| {
                this.child(
                    h_flex().justify_end().child(
                        Button::new("save-memo")
                            .icon(Icon::Save)
                            .label("記録")
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
                )
            })
            // メモが増えても、隣のカードより長くはならず、中でスクロールする。
            .child(
                scroll_area("logs", &self.scroll, memos)
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_h(px(180.)),
            )
    }
}
