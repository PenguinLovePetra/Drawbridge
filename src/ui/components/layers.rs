//! ページの上に重なるもの。ダイアログ、メニュー、通知。
//!
//! ダイアログは同時に1つだけで、重ねて開かない。

use gpui::{AnimationExt as _, ElementId};
use gpui::{
    AnyView, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, Global,
    InteractiveElement as _, IntoElement, KeyBinding, MouseButton, ParentElement as _, Pixels,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    WindowControlArea, actions, anchored, div, point, prelude::FluentBuilder as _, px,
};

use super::menu::{Menu, MenuItem};
use super::motion::{Sweep, entrance, sweep};
use super::survey::corner_marks;
use super::toast::{Toast, Toasts};
use super::{Button, ButtonKind, Scroll, h_flex, heading_mark, scroll_area, surface, v_flex};
use crate::ui::TITLE_BAR_HEIGHT;
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

actions!(layers, [Dismiss, Submit, FocusNext, FocusPrevious]);

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let mut keys = vec![
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
        KeyBinding::new("enter", Submit, Some("Dialog > (TextInput && !multiline)")),
        KeyBinding::new("ctrl-enter", Submit, Some("Dialog")),
    ];
    for context in ["Dialog", "Palette", "Flyout"] {
        keys.push(KeyBinding::new("escape", Dismiss, Some(context)));
    }
    keys
}

struct LayersHandle(Entity<Layers>);

impl Global for LayersHandle {}

pub(super) fn init(cx: &mut App) {
    let toasts = cx.new(|_| Toasts::default());
    let layers = cx.new(|_| Layers {
        modal: None,
        flyout: None,
        toasts,
    });
    cx.set_global(LayersHandle(layers));
}

pub struct Layers {
    modal: Option<Modal>,
    flyout: Option<Flyout>,
    toasts: Entity<Toasts>,
}

struct Modal {
    view: AnyView,
    focus: FocusHandle,
    placement: Placement,
    /// 閉じたときにフォーカスを戻す相手。
    previous: Option<FocusHandle>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Placement {
    Center,
    Top,
}

struct Flyout {
    view: AnyView,
    focus: FocusHandle,
    anchor: Bounds<Pixels>,
    previous: Option<FocusHandle>,
}

impl Layers {
    pub fn handle(cx: &App) -> Entity<Layers> {
        cx.global::<LayersHandle>().0.clone()
    }
}

/// ダイアログが開いている間は、ページ側のショートカットを無視する。
pub fn has_modal(cx: &App) -> bool {
    Layers::handle(cx).read(cx).modal.is_some()
}

pub(super) fn open_modal<V: Render + Focusable>(
    view: Entity<V>,
    placement: Placement,
    window: &mut Window,
    cx: &mut App,
) {
    close_flyout(window, cx);
    if has_modal(cx) {
        return;
    }
    let modal = Modal {
        focus: view.focus_handle(cx),
        view: view.into(),
        placement,
        previous: window.focused(cx),
    };
    Layers::handle(cx).update(cx, |layers, cx| {
        layers.modal = Some(modal);
        cx.notify();
    });
}

pub fn close_modal(window: &mut Window, cx: &mut App) {
    close_flyout(window, cx);
    let modal = Layers::handle(cx).update(cx, |layers, cx| {
        cx.notify();
        layers.modal.take()
    });
    if let Some(previous) = modal.and_then(|modal| modal.previous) {
        previous.focus(window, cx);
    }
}

pub(super) fn open_flyout<V: Render + Focusable>(
    view: Entity<V>,
    anchor: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    close_flyout(window, cx);
    let focus = view.focus_handle(cx);
    let flyout = Flyout {
        focus: focus.clone(),
        view: view.into(),
        anchor,
        previous: window.focused(cx),
    };
    focus.focus(window, cx);
    Layers::handle(cx).update(cx, |layers, cx| {
        layers.flyout = Some(flyout);
        cx.notify();
    });
}

pub fn close_flyout(window: &mut Window, cx: &mut App) {
    let flyout = Layers::handle(cx).update(cx, |layers, cx| {
        cx.notify();
        layers.flyout.take()
    });
    if let Some(previous) = flyout.and_then(|flyout| flyout.previous) {
        previous.focus(window, cx);
    }
}

pub fn open_menu(anchor: Bounds<Pixels>, items: Vec<MenuItem>, window: &mut Window, cx: &mut App) {
    let menu = cx.new(|cx| Menu::new(items, anchor.size.width, cx));
    open_flyout(menu, anchor, window, cx);
}

pub fn show_toast(toast: Toast, cx: &mut App) {
    let toasts = Layers::handle(cx).read(cx).toasts.clone();
    toasts.update(cx, |toasts, cx| toasts.push(toast, cx));
}

#[cfg(test)]
pub fn contains_focus(window: &Window, cx: &App) -> bool {
    top_focus(cx).is_some_and(|focus| focus.contains_focused(window, cx))
}

/// Tabキーでの移動を、開いているダイアログやメニューの中に閉じ込める。
fn move_focus(within: Option<&FocusHandle>, forward: bool, window: &mut Window, cx: &mut App) {
    // 画面にある操作対象の数より十分大きければよい。
    for _ in 0..1000 {
        match forward {
            true => window.focus_next(cx),
            false => window.focus_prev(cx),
        }
        let inside = |handle: &FocusHandle| handle.contains_focused(window, cx);
        if within.is_none_or(inside) {
            return;
        }
    }
    if let Some(handle) = within {
        handle.focus(window, cx);
    }
}

pub fn focus_next(window: &mut Window, cx: &mut App) {
    let within = top_focus(cx);
    move_focus(within.as_ref(), true, window, cx);
}

pub fn focus_previous(window: &mut Window, cx: &mut App) {
    let within = top_focus(cx);
    move_focus(within.as_ref(), false, window, cx);
}

fn top_focus(cx: &App) -> Option<FocusHandle> {
    let layers = Layers::handle(cx).read(cx);
    let flyout = layers.flyout.as_ref().map(|flyout| flyout.focus.clone());
    flyout.or_else(|| layers.modal.as_ref().map(|modal| modal.focus.clone()))
}

impl Render for Layers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let smoke = theme.smoke;
        let modal = self.modal.as_ref().map(|modal| {
            let drop = match modal.placement {
                Placement::Center => 28.,
                Placement::Top => -8.,
            };
            v_flex()
                .id("modal-layer")
                .absolute()
                .inset_0()
                .occlude()
                .items_center()
                .map(|this| match modal.placement {
                    // ダイアログを開いている間も、ウィンドウは動かせるようにする。
                    Placement::Center => this.justify_center().child(
                        div()
                            .id("modal-drag")
                            .window_control_area(WindowControlArea::Drag)
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .h(px(TITLE_BAR_HEIGHT)),
                    ),
                    // 上端の検索欄が、そのまま広がったように見せる。
                    Placement::Top => this.pt(px(8.)),
                })
                .when(modal.placement == Placement::Top, |this| {
                    this.on_mouse_down(MouseButton::Left, |_, window, cx| close_modal(window, cx))
                })
                .child(div().child(modal.view.clone()).with_animation(
                    "modal-in",
                    entrance(320),
                    move |this, t| this.opacity((t * 1.5).min(1.)).mt(px(drop * (1. - t))),
                ))
                .with_animation("smoke-in", entrance(250), move |this, t| {
                    this.bg(smoke.opacity(t))
                })
        });
        let flyout = self.flyout.as_ref().map(|flyout| {
            let anchor = flyout.anchor;
            let gap = if anchor.size.height > px(0.) { 6. } else { 0. };
            let position = point(anchor.left(), anchor.bottom() + px(gap));
            div()
                .id("flyout-layer")
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(|_, window, cx| {
                    cx.stop_propagation();
                    close_flyout(window, cx);
                })
                .child(
                    anchored()
                        .position(position)
                        .snap_to_window_with_margin(px(8.))
                        .child(
                            surface(theme.flyout, theme.radius.flyout, 36., cx)
                                .occlude()
                                // 中を押したときは、外側の「閉じる」を動かさない。
                                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                .child(flyout.view.clone())
                                .children(sweep(
                                    ("flyout-sweep", flyout.view.entity_id()),
                                    Sweep::Down,
                                    theme.flyout,
                                    theme.radius.flyout,
                                    cx,
                                ))
                                .with_animation(
                                    ElementId::from(("flyout-in", flyout.view.entity_id())),
                                    entrance(200),
                                    |this, t| {
                                        this.opacity((t * 1.5).min(1.)).mt(px(-10. * (1. - t)))
                                    },
                                ),
                        ),
                )
        });
        // 開いた直後のフォーカスは、描画してから中身に移す。
        if let Some(modal) = &self.modal
            && self.flyout.is_none()
            && window.focused(cx) == modal.previous
        {
            let focus = modal.focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
        div()
            .absolute()
            .inset_0()
            .children(modal)
            .child(self.toasts.clone())
            .children(flyout)
    }
}

/// ダイアログの中身。
pub trait Form: Render {
    const WIDTH: f32 = 480.;
    /// 実行するボタンの、最小の幅。名前に数を入れるときに、桁でボタンが動かないようにする。
    const SUBMIT_WIDTH: f32 = 0.;

    fn title(&self) -> SharedString;
    fn submit_label(&self) -> SharedString;
    fn submit_icon(&self) -> Icon;

    fn can_submit(&self) -> bool {
        true
    }

    /// 元に戻せない操作。うっかり押さないように、キャンセルを選んだ状態で開く。
    fn destructive(&self) -> bool {
        false
    }

    /// 入力の誤り。ボタンの上に出す。
    fn error(&self) -> Option<SharedString> {
        None
    }

    fn initial_focus(&self, _: &App) -> Option<FocusHandle> {
        None
    }

    /// `true` を返すと閉じる。
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool;
}

struct Dialog<F: Form> {
    form: Entity<F>,
    focus: FocusHandle,
    cancel: FocusHandle,
    scroll: Scroll,
}

pub fn open_dialog<F: Form>(form: Entity<F>, window: &mut Window, cx: &mut App) {
    let cancel = cx.focus_handle().tab_stop(true);
    let initial = match form.read(cx).destructive() {
        true => Some(cancel.clone()),
        false => form.read(cx).initial_focus(cx),
    };
    let dialog = cx.new(|cx| Dialog {
        form,
        focus: cx.focus_handle(),
        cancel,
        scroll: Scroll::default(),
    });
    open_modal(dialog, Placement::Center, window, cx);
    if let Some(initial) = initial {
        initial.focus(window, cx);
    }
}

impl<F: Form> Focusable for Dialog<F> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl<F: Form> Dialog<F> {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let close = self.form.update(cx, |form, cx| {
            let close = form.can_submit() && form.submit(window, cx);
            cx.notify();
            close
        });
        if close {
            close_modal(window, cx);
        }
    }
}

impl<F: Form> Render for Dialog<F> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let form = self.form.read(cx);
        let viewport = window.viewport_size();
        let max_height = viewport.height - px(TITLE_BAR_HEIGHT + 32.);
        let error = form.error().map(|error| {
            h_flex()
                .gap_2()
                .text_color(theme.critical)
                .child(icon(Icon::ErrorCircle, 16.).text_color(theme.critical))
                .child(error)
        });
        surface(theme.card, theme.radius.dialog, 64., cx)
            .children(corner_marks(cx))
            .flex()
            .flex_col()
            .id("dialog")
            .role(Role::Dialog)
            .aria_label(form.title())
            .key_context("Dialog")
            .track_focus(&self.focus)
            .on_action(|_: &Dismiss, window, cx| close_modal(window, cx))
            .on_action(cx.listener(|this, _: &Submit, window, cx| this.submit(window, cx)))
            .occlude()
            .w(px(F::WIDTH).min(viewport.width - px(32.)))
            .max_h(max_height)
            .overflow_hidden()
            .child(
                h_flex()
                    .subtitle()
                    .px_6()
                    .pt_6()
                    .pb_3()
                    .flex_shrink_0()
                    .children(heading_mark(cx))
                    .child(form.title()),
            )
            .child(
                scroll_area(
                    "dialog-content",
                    &self.scroll,
                    div().px_6().pb_2().child(self.form.clone()),
                )
                .flex_1()
                .min_h_0(),
            )
            // 誤りの有無で高さが変わらないように、いつも場所を取っておく。
            .when(!form.destructive(), |this| {
                this.child(div().flex_shrink_0().px_6().h(px(32.)).children(error))
            })
            .child(
                h_flex()
                    .flex_shrink_0()
                    .justify_end()
                    .gap(px(10.))
                    .px_6()
                    .pt_2()
                    .pb_6()
                    .child(
                        Button::new("cancel")
                            .label("キャンセル")
                            .focus_handle(&self.cancel)
                            .on_click(|_, window, cx| close_modal(window, cx)),
                    )
                    .child(
                        div().min_w(px(F::SUBMIT_WIDTH)).child(
                            Button::new("ok")
                                .fill()
                                .kind(match form.destructive() {
                                    true => ButtonKind::Danger,
                                    false => ButtonKind::Accent,
                                })
                                .icon(form.submit_icon())
                                .label(form.submit_label())
                                .disabled(!form.can_submit())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit(window, cx);
                                })),
                        ),
                    ),
            )
            .children(sweep(
                "dialog-sweep",
                Sweep::Right,
                theme.card,
                theme.radius.dialog,
                cx,
            ))
    }
}

type OnConfirm = Box<dyn FnOnce(&mut Window, &mut App)>;

/// 元に戻せない操作の前に確認する。
struct Confirm {
    title: SharedString,
    message: SharedString,
    label: SharedString,
    on_confirm: Option<OnConfirm>,
}

pub fn confirm(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    label: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let form = cx.new(|_| Confirm {
        title: title.into(),
        message: message.into(),
        label: label.into(),
        on_confirm: Some(Box::new(on_confirm)),
    });
    open_dialog(form, window, cx);
}

impl Form for Confirm {
    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn submit_label(&self) -> SharedString {
        self.label.clone()
    }

    fn submit_icon(&self) -> Icon {
        Icon::Delete
    }

    fn destructive(&self) -> bool {
        true
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(on_confirm) = self.on_confirm.take() {
            window.defer(cx, on_confirm);
        }
        true
    }
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pb_4().child(self.message.clone())
    }
}
