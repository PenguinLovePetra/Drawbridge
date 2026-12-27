//! いくつかの中から選ぶ部品。

use std::rc::Rc;

use gpui::{
    AnimationExt as _, App, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Toggled, Transformation, Window, div, prelude::FluentBuilder as _, px, size,
};

use super::motion::{Glider, pop};
use super::{Anchor, CONTROL_HEIGHT, TestId as _, h_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

/// チェックボックスの四角。行全体をクリックできるように、押す処理は持たない。
fn check_mark(checked: bool, cx: &App) -> Div {
    let theme = theme(cx);
    h_flex()
        .justify_center()
        .flex_shrink_0()
        .size(px(20.))
        .rounded(px(theme.radius.small))
        .map(|this| match checked {
            true => this.bg(theme.accent).child(
                icon(Icon::Checkmark, 14.)
                    .text_color(theme.accent_ink)
                    .with_spring("check", pop(cx).to(1.).from(0.4), |this, scale| {
                        this.with_transformation(Transformation::scale(size(scale, scale)))
                    }),
            ),
            false => this.border_2().border_color(theme.groove),
        })
}

/// 1行ずつ選べる項目。右に続けて、細かい情報を置ける。
pub fn check_row(
    id: impl Into<ElementId>,
    label: SharedString,
    checked: bool,
    cx: &App,
) -> Stateful<Div> {
    let content = div().truncate().child(label.clone());
    check_item(id, label, checked, 40., content, cx)
}

/// `label` は読み上げ用の名前。見せるのは `content`。
pub fn check_item(
    id: impl Into<ElementId>,
    label: SharedString,
    checked: bool,
    height: f32,
    content: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    let theme = theme(cx);
    let hover = theme.control;
    let ring = theme.focus_ring();
    h_flex()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(match checked {
            true => Toggled::True,
            false => Toggled::False,
        })
        .tab_index(0)
        .cursor_pointer()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .pl_2()
        .pr_4()
        .gap_3()
        .rounded(px(theme.radius.control))
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.shadow(ring))
        .child(check_mark(checked, cx))
        .child(div().flex_1().min_w_0().child(content))
}

/// 切り替えの1つ。
pub struct Segment {
    icon: Option<Icon>,
    label: SharedString,
    count: Option<usize>,
}

impl Segment {
    pub fn new(label: impl Into<SharedString>) -> Segment {
        Segment {
            icon: None,
            label: label.into(),
            count: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Segment {
        self.icon = Some(icon);
        self
    }

    pub fn count(mut self, count: usize) -> Segment {
        self.count = Some(count);
        self
    }
}

/// 溝の中を白いつまみが滑る切り替え。
pub fn segmented(
    id: &'static str,
    items: impl IntoIterator<Item = Segment>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    const INSET: f32 = 3.;
    let theme = theme(cx);
    let on_select = Rc::new(on_select);
    let thumb = Anchor::default();
    let items = items.into_iter().enumerate().map(|(ix, item)| {
        let on_select = on_select.clone();
        let active = ix == selected;
        let ring = theme.focus_ring();
        let hover = theme.text;
        let color = match active {
            true => theme.thumb_text,
            false => theme.text_secondary,
        };
        h_flex()
            .id((id, ix))
            .test_id(format!("{id}-{ix}"))
            .role(Role::Tab)
            .aria_label(item.label.clone())
            .aria_selected(active)
            .tab_index(0)
            .cursor_pointer()
            .relative()
            .h(px(CONTROL_HEIGHT - INSET * 2.))
            .px_3()
            .gap(px(6.))
            .justify_center()
            .rounded(px(theme.radius.button))
            .whitespace_nowrap()
            // 太さを変えると幅が変わってしまうので、選ばれていなくても同じ太さにする。
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .when(!active, |this| {
                this.hover(move |style| style.text_color(hover))
            })
            .focus_visible(move |style| style.shadow(ring))
            .on_click(move |_, window, cx| on_select(ix, window, cx))
            .when(active, |this| this.child(thumb.marker()))
            .children(item.icon.map(|glyph| icon(glyph, 16.).text_color(color)))
            .child(item.label)
            .children(
                item.count
                    .map(|count| div().caption().text_color(color).child(count.to_string())),
            )
    });
    let items: Vec<_> = items.collect();
    h_flex()
        .id(id)
        .role(Role::TabList)
        .relative()
        .flex_shrink_0()
        .p(px(INSET))
        .rounded(px(theme.radius.button + INSET))
        .bg(theme.track)
        .child(
            Glider::new((id, usize::MAX), Some(thumb.clone()), theme.thumb)
                .rounded(theme.radius.button)
                .raised(),
        )
        .children(items)
}

/// 設定の1行。左にアイコンと名前、右に操作する部品。
pub fn setting_row(
    glyph: Icon,
    label: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let theme = theme(cx);
    h_flex()
        .gap_4()
        .map(|this| match theme.is_survey() {
            // 1行ずつ、間をあけた帯にする。高さの合計は変わらない。
            true => this
                .h(px(56.))
                .my(px(2.))
                .mx_3()
                .px_4()
                .rounded(px(theme.radius.control))
                .bg(theme.track),
            false => this.h(px(60.)).px_5(),
        })
        .child(icon(glyph, 20.).text_color(theme.text_secondary))
        .child(div().flex_1().child(label.into()))
        .child(control)
}
