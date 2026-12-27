use std::rc::Rc;

use gpui::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};

use super::layers::open_menu;
use super::{Anchor, Button, ButtonKind, Mark, MenuItem, ValueHandler};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::theme;

/// 1つを選ぶドロップダウン。
#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    kind: ButtonKind,
    options: Vec<(SharedString, Option<Mark>)>,
    selected: usize,
    width: Option<f32>,
    on_select: ValueHandler<usize>,
}

impl Select {
    pub fn new(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: usize,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Select {
        Select {
            id: id.into(),
            kind: ButtonKind::Standard,
            options: options
                .into_iter()
                .map(|label| (label.into(), None))
                .collect(),
            selected,
            width: None,
            on_select: Rc::new(on_select),
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Select {
        self.kind = kind;
        self
    }

    /// 選択肢を見分けるための印を、順に付ける。
    pub fn marks(mut self, marks: impl IntoIterator<Item = Mark>) -> Select {
        for (option, mark) in self.options.iter_mut().zip(marks) {
            option.1 = Some(mark);
        }
        self
    }

    /// 選んだものの長さで幅が変わらないようにする。
    pub fn width(mut self, width: f32) -> Select {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for Select {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let anchor = Anchor::default();
        let (label, mark) = self.options.get(self.selected).cloned().unwrap_or_default();
        let chevron = match theme(cx).has_badges() {
            true => icon(Icon::CaretDown, 16.).text_color(theme(cx).text),
            false => icon(Icon::ChevronDown, 12.).text_color(theme(cx).text_secondary),
        };
        div()
            .relative()
            .flex_shrink_0()
            .when_some(self.width, |this, width| this.w(px(width)))
            .child(anchor.marker())
            .child(
                Button::new(self.id)
                    .kind(self.kind)
                    .mark(mark)
                    .label(label)
                    .trailing(chevron)
                    .map(|this| match self.width {
                        Some(_) => this.fill(),
                        None => this,
                    })
                    .on_click(move |_, window, cx| {
                        let items = self.options.iter().enumerate().map(|(ix, (label, mark))| {
                            let on_select = self.on_select.clone();
                            MenuItem::new(label.clone())
                                .mark(*mark)
                                .checked(ix == self.selected)
                                .on_click(move |window, cx| on_select(ix, window, cx))
                        });
                        open_menu(anchor.bounds(), items.collect(), window, cx);
                    }),
            )
    }
}
