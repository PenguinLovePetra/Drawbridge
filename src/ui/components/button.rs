use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight,
    Hsla, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Transformation, Window, div, percentage,
    prelude::FluentBuilder as _, px, transparent_black, white,
};

use super::{CONTROL_HEIGHT, Mark, TestId as _, h_flex, lively, mark, tooltip};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{ring, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// カードの上に置く、灰色のボタン。
    Standard,
    /// ページに直接置く、白く浮いたボタン。
    Raised,
    /// 画面で一番大事な操作。1か所につき1つだけ使う。
    Accent,
    /// 元に戻せない操作。
    Danger,
    /// マウスを乗せるまで面のないボタン。
    Subtle,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    kind: ButtonKind,
    icon: Option<Icon>,
    spinning: bool,
    mark: Option<Mark>,
    label: Option<SharedString>,
    trailing: Option<AnyElement>,
    tooltip: Option<SharedString>,
    disabled: bool,
    fill: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Button {
        Button {
            id: id.into(),
            kind: ButtonKind::Standard,
            icon: None,
            spinning: false,
            mark: None,
            label: None,
            trailing: None,
            tooltip: None,
            disabled: false,
            fill: false,
            focus: None,
            on_click: None,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Button {
        self.kind = kind;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Button {
        self.icon = Some(icon);
        self
    }

    /// 処理が終わるのを待つ間、アイコンを回す。
    pub fn spinning(mut self, spinning: bool) -> Button {
        self.spinning = spinning;
        self
    }

    /// 名前の前に置く印。
    pub fn mark(mut self, mark: Option<Mark>) -> Button {
        self.mark = mark;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Button {
        self.label = Some(label.into());
        self
    }

    /// 右端に置く要素。
    pub fn trailing(mut self, element: impl IntoElement) -> Button {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// アイコンだけのボタンには必ず付ける。読み上げにも使う。
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Button {
        self.tooltip = Some(text.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Button {
        self.disabled = disabled;
        self
    }

    /// 親の幅いっぱいに広げる。
    pub fn fill(mut self) -> Button {
        self.fill = true;
        self
    }

    pub fn focus_handle(mut self, handle: &FocusHandle) -> Button {
        self.focus = Some(handle.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Button {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // 押した回数。アイコンの演出に使う。
        let plays = window.use_keyed_state(self.id.clone(), cx, |_, _| 0_usize);
        let played = *plays.read(cx);
        let theme = theme(cx);
        let clear = transparent_black();
        let (rest, hover, pressed): (Hsla, Hsla, Hsla) = match self.kind {
            ButtonKind::Standard => (theme.control, theme.control_hover, theme.control_pressed),
            // 影の上に載るので、透けない色にする。
            ButtonKind::Raised => (
                theme.card,
                theme.card.blend(theme.control),
                theme.card.blend(theme.control_hover),
            ),
            ButtonKind::Accent => (theme.accent, theme.accent_hover, theme.accent_hover),
            ButtonKind::Danger => (
                theme.critical_fill,
                theme.critical_fill.opacity(0.9),
                theme.critical_fill.opacity(0.9),
            ),
            ButtonKind::Subtle => (clear, theme.control, theme.control_hover),
        };
        let filled = matches!(self.kind, ButtonKind::Accent | ButtonKind::Danger);
        let (rest, text) = match (self.disabled, self.kind) {
            (true, ButtonKind::Subtle) => (rest, theme.text_disabled),
            (true, _) => (theme.control, theme.text_disabled),
            (false, ButtonKind::Accent) => (rest, theme.accent_ink),
            (false, ButtonKind::Danger) => (rest, white()),
            (false, _) => (rest, theme.text),
        };
        let shadow = match self.kind {
            _ if self.disabled => Vec::new(),
            ButtonKind::Raised | ButtonKind::Accent | ButtonKind::Danger => theme.shadow(12.),
            ButtonKind::Standard | ButtonKind::Subtle => Vec::new(),
        };
        let icon_only = self.label.is_none();
        let name = self.label.clone().or(self.tooltip.clone());
        h_flex()
            .id(self.id.clone())
            .test_id(self.id.to_string())
            .role(Role::Button)
            .when_some(name, |this, name| this.aria_label(name))
            .h(px(CONTROL_HEIGHT))
            .flex_shrink_0()
            .justify_center()
            .gap_2()
            .when(icon_only, |this| this.w(px(CONTROL_HEIGHT)))
            .when(!icon_only, |this| this.px_4())
            .when(filled, |this| this.font_weight(FontWeight::BOLD))
            .when(self.fill, |this| this.w_full())
            .rounded(px(theme.radius.control))
            .when(self.kind == ButtonKind::Raised, |this| {
                this.border_1().border_color(theme.stroke)
            })
            .shadow(shadow)
            .bg(rest)
            .text_color(text)
            .whitespace_nowrap()
            .children(self.icon.map(|name| {
                let glyph = icon(name, if icon_only { 18. } else { 16. }).text_color(text);
                match self.spinning {
                    false => lively(glyph, name, played, cx),
                    true => glyph
                        .with_animation(
                            "spin",
                            Animation::new(Duration::from_millis(900)).repeat(),
                            |this, t| {
                                this.with_transformation(Transformation::rotate(percentage(t)))
                            },
                        )
                        .into_any_element(),
                }
            }))
            .children(self.mark.map(|value| mark(value, cx)))
            .children(self.label)
            .children(
                self.trailing
                    .map(|trailing| div().ml_auto().child(trailing)),
            )
            .when_some(self.tooltip, |this, text| this.tooltip(tooltip(text)))
            .when(!self.disabled, |this| {
                let ring = match filled {
                    true => ring(text),
                    false => theme.focus_ring(),
                };
                this.tab_index(0)
                    .cursor_pointer()
                    .when_some(self.focus, |this, handle| this.track_focus(&handle))
                    .hover(move |style| style.bg(hover))
                    // 押し込んだ手応えとして、わずかに沈む。
                    .active(move |style| style.bg(pressed).top(px(1.)))
                    .focus_visible(move |style| style.shadow(ring))
                    .when_some(self.on_click, |this, handler| {
                        this.on_click(move |event, window, cx| {
                            plays.update(cx, |plays, cx| {
                                *plays += 1;
                                cx.notify();
                            });
                            handler(event, window, cx);
                        })
                    })
            })
    }
}
