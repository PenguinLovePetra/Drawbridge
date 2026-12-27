//! 名前を打って、目的のものへすぐ移る検索。

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyBinding, MouseButton, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::layers::{Dismiss, Placement, close_modal, open_modal};
use super::menu::Pick;
use super::motion::Glider;
use super::{
    Anchor, Handler, InputEvent, Scroll, TestId as _, TextInput, h_flex, scrollbar, surface, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

const ROW: f32 = 44.;
const VISIBLE_ROWS: f32 = 8.;

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    // 入力欄の中でも効くように、入力欄まで含めた文脈にする。
    [
        ("up", Pick::Previous),
        ("down", Pick::Next),
        ("enter", Pick::Confirm),
    ]
    .into_iter()
    .map(|(key, pick)| KeyBinding::new(key, pick, Some("Palette > TextInput")))
    .collect()
}

pub struct PaletteItem {
    pub icon: Icon,
    pub label: SharedString,
    pub detail: SharedString,
    pub on_pick: Handler,
}

type Search = Box<dyn Fn(&str, &App) -> Vec<PaletteItem>>;

struct Palette {
    input: Entity<TextInput>,
    search: Search,
    items: Vec<PaletteItem>,
    highlighted: usize,
    scroll: Scroll,
    _subscription: Subscription,
}

pub fn open(
    placeholder: &'static str,
    search: impl Fn(&str, &App) -> Vec<PaletteItem> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let palette = cx.new(|cx| {
        let input = cx.new(|cx| {
            TextInput::new("palette-input", placeholder, window, cx)
                .placeholder(placeholder)
                .icon(Icon::Search)
        });
        let subscription = cx.subscribe(&input, |this: &mut Palette, _, _: &InputEvent, cx| {
            this.items = (this.search)(this.input.read(cx).text(), cx);
            this.highlighted = 0;
            this.scroll.jump_to(0.);
            cx.notify();
        });
        Palette {
            input,
            items: search("", cx),
            search: Box::new(search),
            highlighted: 0,
            scroll: Scroll::default(),
            _subscription: subscription,
        }
    });
    open_modal(palette, Placement::Top, window, cx);
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Palette {
    fn pick(&mut self, pick: &Pick, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.items.len();
        if count == 0 {
            return;
        }
        self.highlighted = match pick {
            Pick::Confirm => return self.choose(self.highlighted, window, cx),
            Pick::Next => (self.highlighted + 1) % count,
            Pick::Previous => (self.highlighted + count - 1) % count,
            Pick::First => 0,
            Pick::Last => count - 1,
        };
        // 最初の子は、選んでいる項目の下に敷く面。
        self.scroll.handle().scroll_to_item(self.highlighted + 1);
        cx.notify();
    }

    fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(ix) else {
            return;
        };
        let on_pick = item.on_pick.clone();
        close_modal(window, cx);
        window.defer(cx, move |window, cx| on_pick(window, cx));
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let viewport = window.viewport_size();
        let highlight = Anchor::default();
        let target = (!self.items.is_empty()).then(|| highlight.clone());
        let rows = self.items.iter().enumerate().map(|(ix, item)| {
            h_flex()
                .id(ix)
                .test_id(format!("palette-{ix}"))
                .role(Role::ListBoxOption)
                .aria_label(item.label.clone())
                .aria_selected(ix == self.highlighted)
                .cursor_pointer()
                .flex_shrink_0()
                .h(px(ROW))
                .mx_2()
                .px_3()
                .gap_3()
                .rounded(px(theme.radius.control))
                .relative()
                .when(ix == self.highlighted, |this| {
                    this.child(highlight.marker())
                })
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.highlighted != ix {
                        this.highlighted = ix;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.choose(ix, window, cx)))
                .child(icon(item.icon, 16.).text_color(theme.text_secondary))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(item.label.clone()),
                )
                .child(
                    div()
                        .caption()
                        .flex_shrink_0()
                        .text_color(theme.text_secondary)
                        .child(item.detail.clone()),
                )
        });
        surface(theme.flyout, theme.radius.card, 64., cx)
            .flex()
            .flex_col()
            .id("palette")
            .role(Role::Dialog)
            .aria_label("検索")
            .key_context("Palette")
            .on_action(|_: &Dismiss, window, cx| close_modal(window, cx))
            .on_action(cx.listener(Self::pick))
            .occlude()
            // 背景を押して閉じる処理まで届かないようにする。
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(560.).min(viewport.width - px(32.)))
            .child(div().p_3().child(self.input.clone()))
            .child(
                div()
                    .relative()
                    .child(
                        v_flex()
                            .id("palette-items")
                            .role(Role::ListBox)
                            .max_h(px(ROW * VISIBLE_ROWS).min(viewport.height - px(120.)))
                            .overflow_y_scroll()
                            .track_scroll(self.scroll.handle())
                            .relative()
                            .child(Glider::new("highlight", target, theme.control).barred())
                            .children(rows)
                            .child(self.scroll.driver()),
                    )
                    .child(scrollbar("palette-items", &self.scroll))
                    .pb_2(),
            )
            .when(self.items.is_empty(), |this| {
                this.child(
                    h_flex()
                        .h(px(ROW))
                        .px_5()
                        .pb_2()
                        .text_color(theme.text_secondary)
                        .child("見つかりませんでした"),
                )
            })
    }
}
