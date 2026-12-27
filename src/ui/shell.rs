//! ウィンドウの枠。サイドバー、検索、ウィンドウの操作、通知。

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Font, FontFallbacks,
    FontWeight, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, PathBuilder,
    Render, Role, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    WindowControlArea, actions, canvas, div, font, point, prelude::FluentBuilder as _, px,
    relative, rgb, white,
};

use super::anime::{self, AnimePage};
use super::components::glass::{Pane, Touch};
use super::components::layers::{self, FocusNext, FocusPrevious, has_modal, show_toast};
use super::components::motion::{Glider, Sweep, rise, sweep};
use super::components::palette::{self, PaletteItem};
use super::components::{
    Anchor, Button, Layers, Severity, TestId as _, Toast, glass, h_flex, lively, survey, tooltip,
    v_flex,
};
use super::effects::set_motion;
use super::games::{self, GamesPage};
use super::icon::{Icon, icon};
use super::settings::SettingsPage;
use super::theme::{self, SYMBOL_FONT, SYMBOL_FONT_FALLBACK, TextRamp as _, theme};
use super::{TITLE_BAR_HEIGHT, compact, page_left};
use crate::app::{Library, LibraryEvent};
use crate::domain::{Settings, SortKey, format_duration, search_key, visible_anime, visible_games};

actions!(app, [OpenPalette, AddGame, GoBack]);

pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("ctrl-f", OpenPalette, None),
        KeyBinding::new("ctrl-n", AddGame, None),
        KeyBinding::new("alt-left", GoBack, None),
    ]);
}

/// 機能ごとのページ。機能が増えたらここに足す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Games,
    Anime,
    Settings,
}

impl Page {
    const ALL: [Page; 3] = [Page::Games, Page::Anime, Page::Settings];
    /// サイドバーの上から並べるもの。設定だけは下端に置く。
    const FEATURES: [Page; 2] = [Page::Games, Page::Anime];

    fn label(self) -> &'static str {
        match self {
            Page::Games => "ゲーム",
            Page::Anime => "アニメ",
            Page::Settings => "設定",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Games => Icon::Games,
            Page::Anime => Icon::Movies,
            Page::Settings => Icon::Settings,
        }
    }

    /// 選ばれているときの、塗りつぶしたアイコン。
    fn active_icon(self) -> Icon {
        match self {
            Page::Games => Icon::GamesFilled,
            Page::Anime => Icon::MoviesFilled,
            Page::Settings => Icon::SettingsFilled,
        }
    }
}

pub struct AppView {
    pub(super) library: Entity<Library>,
    pub(super) page: Page,
    pub(super) games: Entity<GamesPage>,
    anime: Entity<AnimePage>,
    settings: Entity<SettingsPage>,
    focus: FocusHandle,
    /// サイドバーの項目を押した回数。アイコンの演出に使う。
    plays: [usize; Page::ALL.len()],
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    pub fn new(library: Entity<Library>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::apply_to_window(window, cx);
        library.update(cx, |library, cx| library.find_new_installs(cx));
        let subscriptions = vec![
            cx.subscribe(&library, |_, _, event, cx| show_toast(toast(event), cx)),
            cx.observe_window_appearance(window, |this, window, cx| {
                let settings = this.library.read(cx).settings().clone();
                refresh_look(&settings, window, cx);
            }),
            // フォーカスのあった部品が消えても、ショートカットが効くようにする。
            cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                // Windowsの設定やSteamで何かを変えて、戻ってきたところかもしれない。
                if window.is_window_active() {
                    let settings = this.library.read(cx).settings().clone();
                    refresh_look(&settings, window, cx);
                    this.library
                        .update(cx, |library, cx| library.find_new_installs(cx));
                }
                cx.notify();
            }),
        ];
        let games = cx.new(|cx| GamesPage::new(library.clone(), cx));
        let anime = cx.new(|cx| AnimePage::new(library.clone(), cx));
        let settings = cx.new(|cx| SettingsPage::new(library.clone(), cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        AppView {
            library,
            page: Page::Games,
            games,
            anime,
            settings,
            focus,
            plays: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    fn open_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // 詳細を見ているときに同じページを押したら、一覧へ戻る。
        if self.page == page {
            match page {
                Page::Games => self
                    .games
                    .update(cx, |games, cx| games.show_list(window, cx)),
                Page::Anime => self.anime.update(cx, |anime, cx| anime.show_list(cx)),
                Page::Settings => {}
            }
        }
        self.page = page;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn open_palette(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity();
        let library = self.library.clone();
        let search = move |query: &str, cx: &App| palette_items(query, &view, &library, cx);
        palette::open("ゲーム、アニメ、操作を検索", search, window, cx);
    }

    fn render_sidebar(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let compact = compact(window);
        let glass = theme.is_glass();
        // ガラスの板は、ウィンドウの縁から離して浮かべる。角の丸みは、中の項目と中心を揃える。
        let (padding, float) = match (glass, compact) {
            (false, _) => (10., 0.),
            (true, false) => (18., 10.),
            (true, true) => (12., 6.),
        };
        let selected = Anchor::default();
        let survey = theme.is_survey();
        let item = |page: Page| {
            let active = self.page == page;
            let (color, glyph) = match active {
                true => (theme.accent_text, page.active_icon()),
                false => (theme.rail_text_secondary, page.icon()),
            };
            let ring = theme.rail_ring();
            let hover = theme.rail_text.opacity(theme.control.a);
            let pressed = theme.rail_text.opacity(theme.control_hover.a);
            let plays = self.plays[page as usize];
            h_flex()
                .id(page.label())
                .test_id(format!("nav-{}", page as usize))
                .role(Role::Tab)
                .aria_label(page.label())
                .aria_selected(active)
                .tab_index(0)
                .cursor_pointer()
                .occlude()
                .relative()
                .h(px(44.))
                .px_3()
                .gap_3()
                .rounded(px(theme.radius.control))
                .whitespace_nowrap()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .when(!active, |this| {
                    this.hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                })
                .focus_visible(move |style| style.shadow(ring))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.plays[page as usize] += 1;
                    this.open_page(page, window, cx);
                }))
                .when(active, |this| this.child(selected.marker()))
                .children(glass.then(|| Touch {
                    id: page.label().into(),
                    radius: theme.radius.control,
                    rim: 0.,
                }))
                .child(lively(
                    icon(glyph, 20.).text_color(color),
                    page.icon(),
                    plays,
                    cx,
                ))
                .map(|this| match compact {
                    true => this.justify_center().tooltip(tooltip(page.label())),
                    false => this.child(page.label()),
                })
        };
        let features = Page::FEATURES.map(&item);
        let settings = item(Page::Settings);
        let logo = h_flex()
            .h(px(TITLE_BAR_HEIGHT))
            .flex_shrink_0()
            .px_3()
            .font(theme.display.clone())
            .text_size(px(16.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.rail_text)
            .map(|this| match (survey, compact) {
                (true, true) => this.justify_center().child(emblem(theme.accent)),
                (true, false) => this
                    .gap(px(9.))
                    .child(emblem(theme.accent))
                    .child("DRAWBRIDGE"),
                (false, true) => this,
                (false, false) => this.child("Drawbridge"),
            });
        let glider = |id, color| Glider::new(id, Some(selected.clone()), color);
        v_flex()
            .id("navigation")
            .role(Role::Navigation)
            .relative()
            .flex_shrink_0()
            .w(px(page_left(window)))
            .h_full()
            .pl(px(padding))
            .pr(px(padding - float))
            .pb(px(padding))
            .gap_1()
            .map(|this| match glass {
                true => {
                    let radius = theme.radius.control + padding - float;
                    // 隣のページは後から描くので、そこまで届く影は、縁で切れて線に見える。
                    let pane = glass::pane(radius, Pane::at(24.).shadow(5.));
                    // 右の縁は、ページの左端にぴったり合わせる。離すと、ページの端で切れた影が、
                    // その間に縦の線になって見える。
                    let slab = div().absolute().inset(px(float)).right_0().child(pane);
                    this.pt(px(float / 2.)).child(slab)
                }
                false => this
                    .border_r_1()
                    .border_color(match theme.dark {
                        true => theme.stroke,
                        false => theme.divider,
                    })
                    .bg(theme.rail)
                    .shadow(theme.shadow(12.)),
            })
            .children(survey::rail_backdrop(cx))
            .child(glider("nav-highlight", theme.accent_soft))
            .children((!glass).then(|| {
                // 暗いサイドバーでは、選択を示す黒い線が沈んでしまう。
                glider("nav-line", if survey { theme.accent } else { theme.mark }).line()
            }))
            .child(logo)
            .children(features)
            .child(div().flex_1())
            .child(settings)
            .into_any_element()
    }
}

/// 名前の前に置く印。左下の欠けた四角。
fn emblem(color: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let mut path = PathBuilder::fill();
            let cut = area.size.height * 0.42;
            path.move_to(area.origin);
            path.line_to(area.top_right());
            path.line_to(area.bottom_right());
            path.line_to(area.bottom_left() + point(cut, px(0.)));
            path.line_to(area.bottom_left() - point(px(0.), cut));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .flex_shrink_0()
    .size(px(16.))
}

/// 押すと検索が開く、入力欄の形をしたボタン。
fn search_button(cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let (hover, ring) = (
        theme.button_if_solid().blend(theme.control),
        theme.focus_ring(),
    );
    h_flex()
        .id("search")
        .test_id("search")
        .role(Role::Button)
        .aria_label("検索")
        .tab_index(0)
        .cursor_pointer()
        .occlude()
        .w(relative(0.4))
        .max_w(px(460.))
        .h(px(40.))
        .px_4()
        .gap_3()
        .rounded(px(theme.radius.pill))
        .relative()
        .map(|this| match theme.is_glass() {
            true => this
                .child(glass::pane(theme.radius.pill, Pane::at(16.)))
                .child(Touch {
                    id: "search".into(),
                    radius: theme.radius.pill,
                    rim: 0.,
                }),
            false => this
                .border_1()
                .border_color(theme.stroke)
                .bg(theme.button_if_solid())
                .shadow(theme.shadow(16.)),
        })
        .text_color(theme.text_secondary)
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.shadow(ring))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenPalette), cx))
        .map(|this| {
            let glyph = |color| icon(Icon::Search, 16.).text_color(color);
            let (name, key) = (
                div().flex_1().truncate().child("検索"),
                div().caption().child("Ctrl K"),
            );
            match theme.has_badges() {
                // 右端の丸にアイコンを入れる。ほかの大事なボタンと同じ形。
                true => this.pr(px(6.)).child(name).child(key).child(
                    h_flex()
                        .justify_center()
                        .size(px(28.))
                        .rounded(px(14.))
                        .bg(theme.mark)
                        .child(glyph(theme.accent)),
                ),
                false => this.child(glyph(theme.text)).child(name).child(key),
            }
        })
}

fn palette_items(
    query: &str,
    view: &Entity<AppView>,
    library: &Entity<Library>,
    cx: &App,
) -> Vec<PaletteItem> {
    const RECENT: usize = 5;
    const LIMIT: usize = 50;
    let all = library.read(cx).games();
    let limit = if query.trim().is_empty() {
        RECENT
    } else {
        LIMIT
    };
    let found = visible_games(all, None, query, SortKey::RecentlyPlayed, false);
    let mut items: Vec<PaletteItem> = found
        .into_iter()
        .take(limit)
        .map(|ix| {
            let (id, view) = (all[ix].id, view.clone());
            PaletteItem {
                icon: Icon::Games,
                label: all[ix].title.clone().into(),
                detail: all[ix].status.label().into(),
                on_pick: Rc::new(move |window, cx| {
                    view.update(cx, |view, cx| {
                        view.page = Page::Games;
                        view.games
                            .update(cx, |games, cx| games.open_detail(id, None, window, cx));
                        cx.notify();
                    });
                }),
            }
        })
        .collect();
    let anime = library.read(cx).anime();
    // 何も打っていないときは、最近遊んだゲームだけを見せる。
    let limit = if limit == RECENT { 0 } else { limit };
    let found = visible_anime(anime, None, query).into_iter().take(limit);
    items.extend(found.map(|ix| {
        let (id, view) = (anime[ix].id, view.clone());
        PaletteItem {
            icon: Icon::Movies,
            label: anime[ix].title.clone().into(),
            detail: anime[ix].status.label().into(),
            on_pick: Rc::new(move |window, cx| {
                view.update(cx, |view, cx| {
                    view.page = Page::Anime;
                    view.anime
                        .update(cx, |anime, cx| anime.open_detail(id, window, cx));
                    cx.notify();
                });
            }),
        }
    }));

    let query = search_key(query);
    let mut command = |glyph: Icon, label: &'static str, detail: &'static str, on_pick| {
        if search_key(label).contains(&query) {
            items.push(PaletteItem {
                icon: glyph,
                label: label.into(),
                detail: detail.into(),
                on_pick,
            });
        }
    };
    let refresh = library.clone();
    command(
        Icon::ArrowSync,
        "ゲームの情報を更新",
        "",
        Rc::new(move |_, cx| refresh.update(cx, Library::refresh)),
    );
    let import = library.clone();
    command(
        Icon::ArrowDownload,
        "Steamのゲームを選んで追加",
        "",
        Rc::new(move |window, cx| games::open_steam_import(import.clone(), window, cx)),
    );
    let riot = library.clone();
    command(
        Icon::Trophy,
        "LoLとTFTの記録を取り込む",
        "",
        Rc::new(move |window, cx| games::open_riot_form(riot.clone(), window, cx)),
    );
    let add = library.clone();
    command(
        Icon::Add,
        "ゲームを手動で追加",
        "Ctrl+N",
        Rc::new(move |window, cx| games::open_add_form(add.clone(), None, window, cx)),
    );
    let add = library.clone();
    command(
        Icon::Movies,
        "アニメを追加",
        "",
        Rc::new(move |window, cx| anime::open_add_anime(add.clone(), window, cx)),
    );
    let import = library.clone();
    command(
        Icon::ArrowDownload,
        "視聴履歴を取り込む",
        "",
        Rc::new(move |window, cx| {
            anime::open_history_import(import.clone(), None, window, cx);
        }),
    );
    let records = view.clone();
    command(
        Icon::Histogram,
        "プレイ記録",
        "",
        Rc::new(move |window, cx| {
            records.update(cx, |view, cx| {
                view.open_page(Page::Games, window, cx);
                view.games.update(cx, |games, cx| games.open_activity(cx));
            });
        }),
    );
    for page in Page::ALL {
        let view = view.clone();
        command(
            page.icon(),
            page.label(),
            "ページ",
            Rc::new(move |window, cx| {
                view.update(cx, |view, cx| view.open_page(page, window, cx));
            }),
        );
    }
    items
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Games => self.games.clone().into_any_element(),
            Page::Anime => self.anime.clone().into_any_element(),
            Page::Settings => self.settings.clone().into_any_element(),
        };
        // ページが変わるたびに、新しい中身が浮き上がる。
        let content = div().size_full().child(page);
        let veil = sweep(
            ("page-sweep", self.page as usize),
            Sweep::Right,
            theme(cx).page,
            0.,
            cx,
        );
        let content = match veil {
            Some(veil) => content.relative().child(veil).into_any_element(),
            None => rise(content, ("page", self.page as usize), 0, cx).into_any_element(),
        };
        let sidebar = self.render_sidebar(window, cx);
        window_frame(Some(sidebar), content, window, cx)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::open_palette))
            .on_action(cx.listener(|this, _: &AddGame, window, cx| {
                if !has_modal(cx) {
                    games::open_add_form(this.library.clone(), None, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| match this.page {
                _ if has_modal(cx) => {}
                Page::Games => this.games.update(cx, |games, cx| games.go_back(window, cx)),
                Page::Anime => this.anime.update(cx, |anime, cx| anime.go_back(cx)),
                Page::Settings => {}
            }))
    }
}

/// Windowsの設定が変わっているかもしれないので、見た目を作り直す。
fn refresh_look(settings: &Settings, window: &mut Window, cx: &mut App) {
    theme::set_theme(settings, cx);
    set_motion(settings.motion, cx);
    theme::apply_to_window(window, cx);
}

/// サイドバー、上端の帯、内容。`sidebar` がなければ、検索もできない画面とみなす。
fn window_frame(
    sidebar: Option<AnyElement>,
    content: AnyElement,
    window: &Window,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let theme = theme(cx);
    let search = sidebar.is_some().then(|| {
        h_flex()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(TITLE_BAR_HEIGHT))
            .justify_center()
            .child(search_button(cx))
    });
    div()
        .id("app")
        .key_context("App")
        .relative()
        .size_full()
        .flex()
        .font(theme.font.clone())
        .body()
        .bg(theme.ground())
        .text_color(theme.text)
        .children(survey::backdrop(cx))
        .children(glass::backdrop(cx))
        .on_action(|_: &FocusNext, window, cx| layers::focus_next(window, cx))
        .on_action(|_: &FocusPrevious, window, cx| layers::focus_previous(window, cx))
        .children(sidebar)
        // ページは上端の帯の下まで広がり、スクロールした中身がその下をくぐる。
        .child(div().flex_1().min_w_0().h_full().tab_group().child(content))
        .child(
            div()
                .id("title-bar")
                .window_control_area(WindowControlArea::Drag)
                .block_mouse_except_scroll()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(TITLE_BAR_HEIGHT)),
        )
        .children(search)
        .child(Layers::handle(cx))
        // ダイアログが開いていても、ウィンドウは閉じられるようにする。
        .child(caption_buttons(window, cx))
}

/// 右上の角に付ける、最小化・最大化・閉じる。
fn caption_buttons(window: &Window, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let text = match window.is_window_active() {
        true => theme.text,
        false => theme.text_disabled,
    };
    let maximize = match window.is_maximized() {
        true => '\u{e923}',
        false => '\u{e922}',
    };
    div()
        .flex()
        .absolute()
        .top_0()
        .right_0()
        .child(caption_button('\u{e921}', WindowControlArea::Min, text, cx))
        .child(caption_button(maximize, WindowControlArea::Max, text, cx))
        .child(caption_button(
            '\u{e8bb}',
            WindowControlArea::Close,
            text,
            cx,
        ))
}

/// 押したときの動作は、領域の種類を見てWindowsが行う。
fn caption_button(
    glyph: char,
    area: WindowControlArea,
    color: gpui::Hsla,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let (hover, pressed, text) = match area {
        WindowControlArea::Close => (rgb(0xc42b1c).into(), rgb(0xb3271a).into(), white()),
        _ => (theme.control, theme.control_hover, theme.text),
    };
    h_flex()
        .id(glyph as usize)
        .window_control_area(area)
        .occlude()
        .w(px(46.))
        .h(px(32.))
        .justify_center()
        .font(Font {
            fallbacks: Some(FontFallbacks::from_fonts(vec![SYMBOL_FONT_FALLBACK.into()])),
            ..font(SYMBOL_FONT)
        })
        .text_size(px(10.))
        .text_color(color)
        .hover(move |style| style.bg(hover).text_color(text))
        .active(move |style| style.bg(pressed).text_color(text))
        .child(glyph.to_string())
}

fn toast(event: &LibraryEvent) -> Toast {
    let (severity, message) = match event {
        LibraryEvent::SessionStarted { title } => {
            (Severity::Info, format!("「{title}」の記録を始めました"))
        }
        LibraryEvent::SessionEnded { title, seconds } if *seconds < 60 => (
            Severity::Info,
            format!("「{title}」は1分未満だったため記録しませんでした"),
        ),
        LibraryEvent::SessionEnded { title, seconds } => (
            Severity::Success,
            format!("「{title}」を{}プレイしました", format_duration(*seconds)),
        ),
        LibraryEvent::Refreshed {
            added,
            updated,
            plays,
        } => {
            let mut changes = Vec::new();
            if *added > 0 {
                changes.push(format!("{added}本を追加し"));
            }
            if *updated > 0 {
                changes.push(format!("{updated}本のプレイ時間を更新し"));
            }
            if *plays > 0 {
                changes.push(format!("プレイ履歴を{plays}件取り込み"));
            }
            match changes.is_empty() {
                true => (Severity::Info, "Steamの情報は最新です".to_owned()),
                false => (Severity::Success, format!("{}ました", changes.join("、"))),
            }
        }
        LibraryEvent::PlaysImported(count) => (
            Severity::Success,
            format!("Steamの記録から、プレイ履歴を{count}件取り込みました"),
        ),
        LibraryEvent::MatchesImported(0) => {
            (Severity::Info, "Riot Gamesの記録は最新です".to_owned())
        }
        LibraryEvent::MatchesImported(count) => (
            Severity::Success,
            format!("Riot Gamesの記録を{count}件取り込みました"),
        ),
        LibraryEvent::Error(message) => (Severity::Error, message.clone()),
    };
    Toast::new(severity, message)
}

/// データを開けなかったときに、理由だけを表示する画面。
pub struct ErrorView {
    message: String,
}

impl ErrorView {
    pub fn new(error: &anyhow::Error, window: &Window, cx: &App) -> Self {
        theme::apply_to_window(window, cx);
        ErrorView {
            message: format!("{error:#}"),
        }
    }
}

impl Render for ErrorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .child(div().subtitle().child("Drawbridgeを開けませんでした"))
            .child(self.message.clone())
            .child(
                Button::new("quit")
                    .label("閉じる")
                    .on_click(|_, _, cx| cx.quit()),
            )
            .into_any_element();
        window_frame(None, content, window, cx)
    }
}
