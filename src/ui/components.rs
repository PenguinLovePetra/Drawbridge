//! このアプリのために作ったUI部品。

mod button;
mod calendar;
mod choice;
mod input;
pub mod layers;
mod lively;
mod menu;
pub mod motion;
mod page;
pub mod palette;
mod rating;
mod scroll;
mod select;
mod slider;
mod toast;

pub use button::{Button, ButtonKind};
pub use calendar::{Turn, date_button};
pub use choice::{Segment, check_mark, segmented, setting_row};
pub use input::{InputEvent, TextInput};
pub use layers::{Form, Layers};
pub use lively::lively;
pub use menu::MenuItem;
pub use page::{PAGE_GAP, PAGE_TOP, page, page_header};
pub use rating::{Rating, stars};
pub use scroll::{Scroll, scroll_area, scrollbar};
pub use select::Select;
pub use slider::{Slider, SliderEvent};
pub use toast::{Severity, Toast};

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Background, Bounds, Context, Div, FontWeight, Hsla,
    InteractiveElement, IntoElement, KeyBinding, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Window, div, fill, pattern_slash, point, prelude::FluentBuilder as _, px, size,
    white,
};

use super::icon::{Icon, icon};
use super::theme::{Backdrop, Corners, TextRamp as _, theme};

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

/// 値を示すだけの棒。
pub fn progress_bar(percent: u8, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .h(px(4.))
        .w_full()
        .rounded(px(theme.radius.pill))
        .bg(theme.groove)
        .when(percent > 0, |this| {
            this.child(
                div()
                    .h_full()
                    .w(gpui::relative(f32::from(percent) / 100.))
                    .rounded(px(theme.radius.pill))
                    .bg(theme.mark),
            )
        })
}

/// 浮いた面。輪郭、影、角の飾りはスタイルで決まるので、面を作るときは必ずこれを使う。
pub fn surface(fill: Hsla, radius: f32, elevation: f32, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .relative()
        .rounded(px(radius))
        .border_1()
        .border_color(theme.stroke)
        .bg(fill)
        .shadow(theme.shadow(elevation))
        .when(theme.style.surface.corners == Corners::Brackets, |this| {
            this.child(brackets(theme.mark))
        })
}

/// ページに置くカード。
pub fn card(cx: &App) -> Div {
    let theme = theme(cx);
    surface(theme.card, theme.radius.card, 16., cx)
}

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
                let (radius, shadow) = (px(theme.radius.card), theme.shadow(16.));
                for &card in painted.borrow().iter() {
                    window.paint_drop_shadows(card, radius.into(), &shadow);
                }
            },
        )
        .absolute()
    }

    pub fn card(&self, cx: &App) -> Div {
        let cards = self.0.clone();
        let marker = gpui::canvas(
            // 輪郭の内側に置かれるので、その分だけ広げる。
            move |area, _, _| cards.borrow_mut().push(area.dilate(px(1.))),
            |_, _, _, _| {},
        );
        card(cx)
            .shadow(Vec::new())
            .child(marker.absolute().inset_0())
    }
}

/// 四隅だけをなぞる線。
fn brackets(color: Hsla) -> impl IntoElement {
    const LENGTH: f32 = 9.;
    const WIDTH: f32 = 2.;
    gpui::canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            for (width, height) in [(LENGTH, WIDTH), (WIDTH, LENGTH)] {
                let line = size(px(width), px(height));
                for x in [area.left(), area.right() - line.width] {
                    for y in [area.top(), area.bottom() - line.height] {
                        window.paint_quad(fill(Bounds::new(point(x, y), line), color));
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// ページの地の模様。
pub fn backdrop(cx: &App) -> Option<impl IntoElement + use<>> {
    const STEP: f32 = 40.;
    let theme = theme(cx);
    let color = theme.pattern;
    (theme.style.surface.backdrop == Backdrop::Grid).then(|| {
        gpui::canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let steps = |length: Pixels| {
                    (1..=(length.as_f32() / STEP) as usize).map(|ix| px(ix as f32 * STEP))
                };
                for x in steps(area.size.width) {
                    let line = Bounds::new(
                        area.origin + point(x, px(0.)),
                        size(px(1.), area.size.height),
                    );
                    window.paint_quad(fill(line, color));
                }
                for y in steps(area.size.height) {
                    let line = Bounds::new(
                        area.origin + point(px(0.), y),
                        size(area.size.width, px(1.)),
                    );
                    window.paint_quad(fill(line, color));
                }
            },
        )
        .absolute()
        .inset_0()
    })
}

/// ページの見出しの前に置く印。
pub fn heading_mark(cx: &App) -> Option<Div> {
    let theme = theme(cx);
    theme.style.surface.heading_mark.then(|| {
        let bar = |width: f32| div().h(px(20.)).w(px(width));
        h_flex()
            .flex_shrink_0()
            .gap(px(3.))
            .pr_2()
            .child(bar(6.).bg(theme.accent))
            .child(bar(16.).bg(pattern_slash(theme.accent, 2., 3.)))
    })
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
