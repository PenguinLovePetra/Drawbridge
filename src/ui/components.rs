//! このアプリのために作ったUI部品。

mod button;
mod calendar;
mod choice;
mod cover;
pub mod glass;
pub mod heatmap;
mod input;
pub mod layers;
mod lively;
mod menu;
pub mod motion;
mod page;
pub mod palette;
mod peek;
mod rating;
mod scroll;
mod select;
pub mod survey;
mod tilt;
mod toast;

pub use button::{Button, ButtonKind};
pub use calendar::{Days, Turn, date_button, hover_day};
pub use choice::{Segment, check_item, check_row, segmented, setting_row};
pub use cover::{CoverTile, LIST_TOP, TILE_PADDING, Tile, cover, pointer_in};
pub use input::{InputEvent, TextInput};
pub use layers::{Form, Layers};
pub use lively::lively;
pub use menu::MenuItem;
pub use page::{PAGE_GAP, PAGE_TOP, page, page_header, title_menu};
pub use peek::{Peek, Summary};
pub use rating::{Rating, stars};
pub use scroll::{Scroll, scroll_area, scrollbar};
pub use select::Select;
pub use toast::{Severity, Toast};

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Background, Bounds, ClickEvent, Context, Div,
    ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, KeyBinding, ParentElement as _,
    Pixels, Render, SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px, white,
};

use super::icon::{Icon, icon};
use super::theme::{TextRamp as _, theme};
use survey::{corner_marks, slashes};

/// 部品から呼び出し側へ知らせる処理。
type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
/// 新しい値も渡すもの。
type ValueHandler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

pub const CONTROL_HEIGHT: f32 = 36.;

pub fn init(cx: &mut App) {
    let mut keys: Vec<KeyBinding> = Vec::new();
    keys.extend(input::key_bindings());
    keys.extend(layers::key_bindings());
    keys.extend(menu::key_bindings());
    keys.extend(palette::key_bindings());
    cx.bind_keys(keys);
    layers::init(cx);
}

pub fn h_flex() -> Div {
    div().flex().items_center()
}

pub fn v_flex() -> Div {
    div().flex().flex_col()
}

pub trait TestId: InteractiveElement {
    /// 画面のテストから要素を探すための名前。リリースビルドでは何も残らない。
    fn test_id(self, id: impl Into<SharedString>) -> Self {
        let id = id.into();
        self.debug_selector(move || id.to_string())
    }
}

impl<T: InteractiveElement> TestId for T {}

struct Tooltip(SharedString);

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        // カーソルと重ならないように離す。
        div().pt_2().pl_2().child(
            div()
                .caption()
                .font_weight(FontWeight::BOLD)
                .px_3()
                .py(px(6.))
                .rounded(px(theme.radius.control))
                .bg(theme.tooltip)
                .text_color(white())
                .when(theme.is_glass(), |this| {
                    this.border_1().border_color(theme.stroke)
                })
                .shadow(theme.shadow(16.))
                .child(self.0.clone()),
        )
    }
}

/// 選択肢を見分けるための印。
#[derive(Clone, Copy)]
pub enum Mark {
    /// 色の付いたアイコン。
    Icon(Icon, Hsla),
    /// 色の見本。地の色の丸に、アクセントカラーの点を載せる。
    Swatch { page: Background, accent: Hsla },
}

fn mark(mark: Mark, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let round = move |diameter: f32| {
        div()
            .flex_shrink_0()
            .size(px(diameter))
            .rounded(px(diameter / 2.))
    };
    match mark {
        Mark::Icon(glyph, color) => icon(glyph, 16.).text_color(color).into_any_element(),
        Mark::Swatch { page, accent } => round(18.)
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(theme.groove)
            .bg(page)
            .child(round(8.).bg(accent))
            .into_any_element(),
    }
}

/// 幅を `widest` に合わせた文字。文字数が変わっても、隣のものが動かない。
pub fn steady(text: impl Into<SharedString>, widest: impl Into<SharedString>) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .whitespace_nowrap()
        // 幅を決めるためだけの文字。
        .child(div().opacity(0.).child(widest.into()))
        .child(div().absolute().inset_0().child(text.into()))
}

/// 見出しの付いたカード。並べると、同じ幅に広がる。
pub fn section(
    glyph: Icon,
    title: &'static str,
    action: Option<impl IntoElement>,
    shadows: &CardShadows,
    cx: &App,
) -> Div {
    let theme = theme(cx);
    let survey = theme.is_survey();
    shadows
        .card(cx)
        .flex()
        .flex_col()
        .flex_1()
        .flex_basis(px(340.))
        .min_w_0()
        .gap_3()
        .p_5()
        .child(
            h_flex()
                .h(px(36.))
                .justify_between()
                .child(
                    h_flex()
                        .gap_2()
                        .body_strong()
                        .when(survey, |this| {
                            this.child(div().w(px(4.)).h(px(18.)).mr(px(2.)).bg(theme.accent))
                        })
                        .child(icon(glyph, 18.).text_color(match survey {
                            true => theme.text,
                            false => theme.text_secondary,
                        }))
                        .child(title),
                )
                .when(survey, |this| {
                    // 見出しから右へ伸びる線と、その端の印。
                    this.child(
                        h_flex()
                            .flex_1()
                            .px_4()
                            .child(div().flex_1().h(px(1.)).bg(theme.groove))
                            .child(div().size(px(4.)).bg(theme.mark)),
                    )
                })
                .children(action),
        )
}

pub fn field(glyph: Icon, label: &'static str, control: impl IntoElement, cx: &App) -> Div {
    let color = theme(cx).text_secondary;
    v_flex()
        .gap(px(6.))
        .child(
            h_flex()
                .gap(px(6.))
                .caption()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(icon(glyph, 14.).text_color(color))
                .child(label),
        )
        .child(control)
}

/// 記録を読むときに目立たないよう、その行にマウスを乗せるまでは薄くしておく。
pub fn delete_button(
    id: impl Into<ElementId>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .opacity(0.3)
        .group_hover("record", |style| style.opacity(1.))
        .child(
            Button::new(id)
                .kind(ButtonKind::Subtle)
                .icon(Icon::Dismiss)
                .tooltip("この記録を削除")
                .on_click(on_click),
        )
}

/// ページの見出しの前に置く印。
pub fn heading_mark(cx: &App) -> Option<impl IntoElement + use<>> {
    slashes(cx)
}

/// 浮いた面。輪郭と影はスタイルで決まるので、面を作るときは必ずこれを使う。
pub fn surface(fill: Hsla, radius: f32, elevation: f32, cx: &App) -> Div {
    match theme(cx).is_glass() {
        // 影も、ガラスが自分で描く。先に描くと、透けた面の中まで暗くなる。
        true => slab(fill, radius, glass::Pane::at(elevation), cx),
        false => slab(fill, radius, glass::Pane::at(0.), cx).shadow(theme(cx).shadow(elevation)),
    }
}

/// 影のない面。ガラスなら `pane` を敷く。
fn slab(fill: Hsla, radius: f32, pane: glass::Pane, cx: &App) -> Div {
    let theme = theme(cx);
    let base = div().relative().rounded(px(radius));
    match theme.is_glass() {
        true => base.child(glass::pane(radius, pane)),
        false => base.border_1().border_color(theme.stroke).bg(fill),
    }
}

/// ページに置くカード。
pub fn card(cx: &App) -> Div {
    let theme = theme(cx);
    surface(theme.card, theme.radius.card, CARD_ELEVATION, cx).children(corner_marks(cx))
}

const CARD_ELEVATION: f32 = 16.;

/// 並んだカードの影。
///
/// カードが1枚ずつ影を落とすと、後から描くカードの影が隣のカードの面に乗って、縁がくすむ。
/// 影だけを先にまとめて描けば、どのカードの面も汚れない。
#[derive(Clone, Default)]
pub struct CardShadows(Rc<RefCell<Vec<Bounds<Pixels>>>>);

impl CardShadows {
    /// カードより先に、同じ親へ置く。
    pub fn layer(&self) -> impl IntoElement + use<> {
        let (cards, painted) = (self.0.clone(), self.0.clone());
        gpui::canvas(
            move |_, _, _| cards.borrow_mut().clear(),
            move |_, _, window, cx| {
                let theme = theme(cx);
                let (radius, glass) = (theme.radius.card, theme.is_glass());
                let shadow = theme.shadow(CARD_ELEVATION);
                for &card in painted.borrow().iter() {
                    match glass {
                        true => {
                            glass::Pane::at(CARD_ELEVATION).paint_shadow(card, radius, window);
                        }
                        false => window.paint_drop_shadows(card, px(radius).into(), &shadow),
                    }
                }
            },
        )
        .absolute()
    }

    pub fn card(&self, cx: &App) -> Div {
        let cards = self.0.clone();
        // 輪郭があれば、その内側に置かれるので、その分だけ広げる。
        let border = if theme(cx).is_glass() { 0. } else { 1. };
        let marker = gpui::canvas(
            move |area, _, _| cards.borrow_mut().push(area.dilate(px(border))),
            |_, _, _, _| {},
        );
        let theme = theme(cx);
        let pane = glass::Pane::at(CARD_ELEVATION).shadow(0.);
        slab(theme.card, theme.radius.card, pane, cx)
            .children(corner_marks(cx))
            .child(marker.absolute().inset_0())
    }
}

/// 描画した場所を覚えておき、メニューなどをその隣に出すために使う。
#[derive(Clone, Default)]
pub struct Anchor(Rc<Cell<Bounds<Pixels>>>);

impl Anchor {
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.get()
    }

    /// 場所を知りたい要素の子として置く。その要素には `relative` が必要。
    pub fn marker(&self) -> impl IntoElement + use<> {
        let anchor = self.0.clone();
        gpui::canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
            .absolute()
            .inset_0()
    }
}
