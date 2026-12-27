use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, BoxShadow, ClickEvent, ElementId, FocusHandle,
    FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Transformation, Window, div,
    percentage, prelude::FluentBuilder as _, px, relative, transparent_black, white,
};

use super::motion::glide;
use super::{CONTROL_HEIGHT, Mark, TestId as _, glass, h_flex, lively, mark, tooltip};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{Theme, ring, theme};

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

/// 面の色。何もしていないとき、乗せたとき、押したとき。
fn faces(kind: ButtonKind, theme: &Theme) -> [Hsla; 3] {
    match kind {
        ButtonKind::Standard => [theme.button, theme.button_hover, theme.button_pressed],
        // 影の上に載るので、透けない色にする。
        ButtonKind::Raised => {
            let face = theme.card.blend(theme.button_if_solid());
            let over = |tint| face.blend(tint);
            [face, over(theme.control), over(theme.control_hover)]
        }
        ButtonKind::Accent => [theme.accent, theme.accent_hover, theme.accent_hover],
        ButtonKind::Danger => {
            let pressed = theme.critical_fill.opacity(0.9);
            [theme.critical_fill, pressed, pressed]
        }
        ButtonKind::Subtle => [transparent_black(), theme.control, theme.control_hover],
    }
}

/// 隙間をあけて外側に引く、二重の輪郭。
fn double_outline(gap: Hsla, line: Hsla, reach: f32) -> Vec<BoxShadow> {
    let layer =
        |color, spread: f32| BoxShadow::new(px(0.), px(0.), color).spread_radius(px(spread));
    vec![layer(line, reach + 1.5), layer(gap, reach)]
}

/// 乗せている間、左から色が満ちる面。`round` は、アイコンだけのボタンで、中央から広がる。
fn filling(id: &ElementId, color: Hsla, over: bool, round: bool, cx: &App) -> impl IntoElement {
    let radius = px(theme(cx).radius.button.min(CONTROL_HEIGHT / 2.));
    let amount = if over { 1. } else { 0. };
    div().absolute().rounded(radius).bg(color).with_spring(
        ElementId::NamedChild(Arc::new(id.clone()), "filling".into()),
        glide(cx).with_epsilon(0.01).to(amount),
        move |this, amount| {
            let amount = amount.clamp(0., 1.);
            let edge = if round {
                relative((1. - amount) / 2.)
            } else {
                relative(0.)
            };
            this.left(edge)
                .top(edge)
                .w(relative(amount))
                .h(if round {
                    relative(amount)
                } else {
                    relative(1.)
                })
                .opacity((amount * 3.).min(1.))
        },
    )
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // 押した回数。アイコンの演出に使う。
        let plays = window.use_keyed_state(self.id.clone(), cx, |_, _| 0_usize);
        let played = *plays.read(cx);
        let badged = theme(cx).has_badges();
        // 動きの付いた面を描くときだけ、乗っているかを覚える。
        let over = badged.then(|| {
            let id = ElementId::NamedChild(Arc::new(self.id.clone()), "over".into());
            window.use_keyed_state(id, cx, |_, _| false)
        });
        let is_over = !self.disabled && over.as_ref().is_some_and(|over| *over.read(cx));
        let theme = theme(cx);
        // 触れた光は、面より上、名前より下に描く。
        let glass = (theme.is_glass() && !self.disabled).then(|| {
            let raised = self.kind == ButtonKind::Raised;
            let pane = raised.then(|| glass::pane(theme.radius.button, glass::Pane::at(12.)));
            let rim = match self.kind {
                ButtonKind::Accent | ButtonKind::Danger => 0.5,
                ButtonKind::Standard => 0.12,
                ButtonKind::Raised | ButtonKind::Subtle => 0.,
            };
            let touch = glass::Touch {
                id: self.id.clone(),
                radius: theme.radius.button,
                rim,
            };
            div().absolute().inset_0().children(pane).child(touch)
        });
        let [rest, hover, pressed] = faces(self.kind, theme);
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
            ButtonKind::Accent | ButtonKind::Danger if badged => {
                let reach = if is_over { 3.5 } else { 2. };
                double_outline(theme.card, theme.mark, reach)
            }
            // 浮いたガラスの影は、ガラスが描く。
            ButtonKind::Raised if theme.is_glass() => Vec::new(),
            ButtonKind::Raised | ButtonKind::Accent | ButtonKind::Danger => theme.shadow(12.),
            ButtonKind::Standard | ButtonKind::Subtle => Vec::new(),
        };
        let icon_only = self.label.is_none();
        let name = self.label.clone().or(self.tooltip.clone());
        let picture = |size: f32, color: Hsla| {
            self.icon.map(|name| {
                let glyph = icon(name, size).text_color(color);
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
            })
        };
        let radius = px(theme.radius.button);
        let base = h_flex()
            .id(self.id.clone())
            .test_id(self.id.to_string())
            .role(Role::Button)
            .when_some(name, |this, name| this.aria_label(name))
            .relative()
            .h(px(CONTROL_HEIGHT))
            .flex_shrink_0()
            .justify_center()
            .gap_2()
            .when(icon_only, |this| this.w(px(CONTROL_HEIGHT)))
            .when(filled, |this| this.font_weight(FontWeight::BOLD))
            .when(self.fill, |this| this.w_full())
            .rounded(radius)
            .when(
                match self.kind {
                    ButtonKind::Raised => !theme.is_glass(),
                    ButtonKind::Standard => badged,
                    _ => false,
                },
                |this| this.border_1().border_color(theme.stroke),
            )
            .shadow(shadow)
            .bg(rest)
            .children(glass)
            .text_color(text)
            .whitespace_nowrap();
        let base = match badged && filled && !icon_only {
            // 名前を中央に、アイコンを右端の丸に置く。
            true => {
                const BADGE: f32 = 26.;
                let ink = if self.disabled {
                    theme.text_disabled
                } else {
                    text
                };
                let badge = h_flex()
                    .justify_center()
                    .flex_shrink_0()
                    .size(px(BADGE))
                    .rounded(px(BADGE / 2.))
                    .bg(ink)
                    .children(picture(16., if self.disabled { theme.card } else { rest }));
                let line = div().flex_1().h(px(1.)).bg(ink.opacity(0.55));
                let dot = div().flex_shrink_0().size(px(4.)).rounded(px(2.)).bg(ink);
                base.pl_4()
                    .pr(px(5.))
                    .children(self.fill.then(|| {
                        // 線を引けないほど狭ければ、折り返した先で切れて、見えなくなる。
                        let line = h_flex().flex_1().min_w(px(36.)).child(dot).child(line);
                        h_flex()
                            .flex_1()
                            .flex_wrap()
                            .h(px(4.))
                            .overflow_hidden()
                            .child(div().w(px(1.)).h_full())
                            .child(line)
                    }))
                    .children(self.label)
                    .child(badge)
            }
            false => base
                .when(!icon_only, |this| this.px_4())
                .when(badged && !filled && !self.disabled, |this| {
                    this.child(filling(&self.id, theme.accent, is_over, icon_only, cx))
                })
                .children(picture(if icon_only { 18. } else { 16. }, text))
                .children(self.mark.map(|value| mark(value, cx)))
                .children(self.label),
        };
        base.children(
            self.trailing
                .map(|trailing| div().ml_auto().child(trailing)),
        )
        .when_some(self.tooltip, |this, text| this.tooltip(tooltip(text)))
        .when_some(over, |this, over| {
            this.on_hover(move |inside, _, cx| {
                over.update(cx, |over, cx| {
                    *over = *inside;
                    cx.notify();
                });
            })
        })
        .when(!self.disabled, |this| {
            let ring = match filled {
                true => ring(text),
                false => theme.focus_ring(),
            };
            this.tab_index(0)
                .cursor_pointer()
                .when_some(self.focus, |this, handle| this.track_focus(&handle))
                .map(|this| match badged && !filled {
                    // 色は、満ちていく面が変える。
                    true => this,
                    false => this.hover(move |style| style.bg(hover)),
                })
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
