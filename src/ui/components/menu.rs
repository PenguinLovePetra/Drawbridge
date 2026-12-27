use std::rc::Rc;

use gpui::{
    Action, App, Context, FocusHandle, Focusable, FontWeight, InteractiveElement as _, IntoElement,
    KeyBinding, ParentElement as _, Pixels, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use super::layers::{Dismiss, close_flyout};
use super::motion::Glider;
use super::{Anchor, Handler, Mark, Scroll, TestId as _, h_flex, lively, mark, v_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

/// 選択肢の一覧で、キーボードから選ぶための操作。パレットでも使う。
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = menu, no_json)]
pub(super) enum Pick {
    Previous,
    Next,
    First,
    Last,
    Confirm,
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    [
        ("up", Pick::Previous),
        ("down", Pick::Next),
        ("home", Pick::First),
        ("end", Pick::Last),
        ("enter", Pick::Confirm),
        ("space", Pick::Confirm),
    ]
    .into_iter()
    .map(|(key, pick)| KeyBinding::new(key, pick, Some("Menu")))
    .collect()
}

enum Kind {
    Item,
    Header,
    Separator,
}

pub struct MenuItem {
    kind: Kind,
    label: SharedString,
    icon: Option<Icon>,
    mark: Option<Mark>,
    detail: SharedString,
    checked: Option<bool>,
    disabled: bool,
    destructive: bool,
    on_click: Option<Handler>,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> MenuItem {
        MenuItem {
            kind: Kind::Item,
            label: label.into(),
            icon: None,
            mark: None,
            detail: SharedString::default(),
            checked: None,
            disabled: false,
            destructive: false,
            on_click: None,
        }
    }

    pub fn header(label: impl Into<SharedString>) -> MenuItem {
        MenuItem {
            kind: Kind::Header,
            ..MenuItem::new(label)
        }
    }

    pub fn separator() -> MenuItem {
        MenuItem {
            kind: Kind::Separator,
            ..MenuItem::new("")
        }
    }

    pub fn icon(mut self, icon: Icon) -> MenuItem {
        self.icon = Some(icon);
        self
    }

    /// アイコンの代わりに置く印。
    pub fn mark(mut self, mark: Option<Mark>) -> MenuItem {
        self.mark = mark;
        self
    }

    /// 右端に小さく添える文字。
    pub fn detail(mut self, detail: impl Into<SharedString>) -> MenuItem {
        self.detail = detail.into();
        self
    }

    /// いくつかの中から1つを選ぶ項目。
    pub fn checked(mut self, checked: bool) -> MenuItem {
        self.checked = Some(checked);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> MenuItem {
        self.disabled = disabled;
        self
    }

    /// 消す操作。赤で示す。
    pub fn destructive(mut self) -> MenuItem {
        self.destructive = true;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> MenuItem {
        self.on_click = Some(Rc::new(handler));
        self
    }

    fn selectable(&self) -> bool {
        matches!(self.kind, Kind::Item) && !self.disabled
    }
}

pub(super) struct Menu {
    items: Vec<MenuItem>,
    min_width: Pixels,
    highlighted: Option<usize>,
    focus: FocusHandle,
    scroll: Scroll,
}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Menu {
    pub fn new(items: Vec<MenuItem>, min_width: Pixels, cx: &mut Context<Self>) -> Menu {
        let scroll = Scroll::default();
        let highlighted = items.iter().position(|item| item.checked == Some(true));
        if let Some(ix) = highlighted {
            // 最初の子は、選んでいる項目の下に敷く面。
            scroll.handle().scroll_to_item(ix + 1);
        }
        Menu {
            items,
            min_width,
            highlighted,
            focus: cx.focus_handle(),
            scroll,
        }
    }

    fn pick(&mut self, pick: &Pick, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.items.len();
        let selectable = |ix: &usize| self.items[*ix].selectable();
        let next = match (pick, self.highlighted) {
            (Pick::Confirm, Some(ix)) => return self.choose(ix, window, cx),
            (Pick::Confirm, None) => return,
            (Pick::Next, Some(ix)) => (ix + 1..count).chain(0..ix).find(selectable),
            (Pick::Previous, Some(ix)) => (0..ix).rev().chain((ix..count).rev()).find(selectable),
            (Pick::Next | Pick::First, _) => (0..count).find(selectable),
            (Pick::Previous | Pick::Last, _) => (0..count).rev().find(selectable),
        };
        self.highlighted = next.or(self.highlighted);
        if let Some(ix) = self.highlighted {
            self.scroll.handle().scroll_to_item(ix + 1);
        }
        cx.notify();
    }

    fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = &self.items[ix];
        if !item.selectable() {
            return;
        }
        let handler = item.on_click.clone();
        close_flyout(window, cx);
        if let Some(handler) = handler {
            window.defer(cx, move |window, cx| handler(window, cx));
        }
    }

    fn render_item(
        &self,
        ix: usize,
        item: &MenuItem,
        has_icons: bool,
        highlight: &Anchor,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let theme = theme(cx);
        match item.kind {
            Kind::Separator => div()
                .flex_shrink_0()
                .h(px(1.))
                .my(px(6.))
                .mx(px(18.))
                .bg(theme.divider)
                .into_any_element(),
            Kind::Header => div()
                .caption()
                .flex_shrink_0()
                .px(px(18.))
                .pt_2()
                .pb_1()
                .text_color(theme.text_secondary)
                .child(item.label.clone())
                .into_any_element(),
            Kind::Item => {
                let text = match item.disabled {
                    true => theme.text_disabled,
                    false if item.destructive => theme.critical,
                    false => theme.text,
                };
                let role = match item.checked {
                    Some(_) => Role::MenuItemRadio,
                    None => Role::MenuItem,
                };
                let checked = item.checked == Some(true);
                let leading = match (item.mark, item.icon) {
                    (Some(value), _) => Some(mark(value, cx)),
                    (None, Some(name)) => {
                        // 選ぼうとしている項目のアイコンが、返事をするように動く。
                        let plays = usize::from(self.highlighted == Some(ix));
                        Some(lively(icon(name, 16.).text_color(text), name, plays, cx))
                    }
                    (None, None) => None,
                };
                h_flex()
                    .id(ix)
                    .test_id(format!("menu-{}", item.label))
                    .role(role)
                    .aria_label(item.label.clone())
                    .flex_shrink_0()
                    .relative()
                    .h(px(36.))
                    .mx(px(6.))
                    .px_3()
                    .gap_3()
                    .rounded(px(theme.radius.control))
                    .whitespace_nowrap()
                    .text_color(text)
                    .when(self.highlighted == Some(ix), |this| {
                        this.child(highlight.marker())
                    })
                    .when(item.selectable(), |this| {
                        this.cursor_pointer()
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if this.highlighted != Some(ix) {
                                    this.highlighted = Some(ix);
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose(ix, window, cx);
                            }))
                    })
                    .when(has_icons, |this| {
                        this.child(
                            h_flex()
                                .justify_center()
                                .size_4()
                                .flex_shrink_0()
                                .children(leading),
                        )
                    })
                    .child(item.label.clone())
                    .child(
                        h_flex()
                            .ml_auto()
                            .pl_4()
                            .gap_2()
                            .caption()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(theme.text_secondary)
                            .child(item.detail.clone())
                            // 選択肢のあるメニューでは、印のない行も同じ場所を空ける。
                            .when(item.checked.is_some(), |this| {
                                this.child(div().size_4().children(checked.then(|| {
                                    icon(Icon::Checkmark, 16.).text_color(theme.accent_text)
                                })))
                            }),
                    )
                    .into_any_element()
            }
        }
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_icons = self
            .items
            .iter()
            .any(|item| item.icon.is_some() || item.mark.is_some());
        let highlight = Anchor::default();
        let target = self.highlighted.map(|_| highlight.clone());
        v_flex()
            .id("menu")
            .role(Role::Menu)
            .key_context("Flyout Menu")
            .track_focus(&self.focus)
            .on_action(|_: &Dismiss, window, cx| close_flyout(window, cx))
            .on_action(cx.listener(Self::pick))
            .min_w(self.min_width.max(px(140.)))
            .max_h(px(480.))
            .overflow_y_scroll()
            .track_scroll(self.scroll.handle())
            .py(px(6.))
            .child(Glider::new("highlight", target, theme(cx).control).barred())
            .children(
                self.items
                    .iter()
                    .enumerate()
                    .map(|(ix, item)| self.render_item(ix, item, has_icons, &highlight, cx)),
            )
            .child(self.scroll.driver())
    }
}
