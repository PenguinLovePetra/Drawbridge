//! 持っているSteamゲームから選んで、ライブラリに加える。

use std::ops::Range;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Toggled, UniformListScrollHandle,
    Window, div, prelude::FluentBuilder as _, px, uniform_list,
};

use crate::app::Library;
use crate::domain::{SteamChoice, SteamChoices, SteamGame, format_duration, search_key};
use crate::ui::components::layers::{open_dialog, show_toast};
use crate::ui::components::{
    Form, Scroll, Segment, Severity, TestId as _, TextInput, Toast, check_mark, h_flex, scrollbar,
    segmented, tooltip, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

const ROW_HEIGHT: f32 = 40.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    All,
    Installed,
    NotInstalled,
}

impl Shown {
    const ALL: [Shown; 3] = [Shown::All, Shown::Installed, Shown::NotInstalled];

    fn label(self) -> &'static str {
        match self {
            Shown::All => "すべて",
            Shown::Installed => "インストール済み",
            Shown::NotInstalled => "未インストール",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Shown::All => Icon::Apps,
            Shown::Installed => Icon::CheckmarkOutline,
            Shown::NotInstalled => Icon::CloudDownload,
        }
    }

    fn includes(self, game: &SteamGame) -> bool {
        match self {
            Shown::All => true,
            Shown::Installed => game.install_dir.is_some(),
            Shown::NotInstalled => game.install_dir.is_none(),
        }
    }
}

enum State {
    Loading,
    Failed(SharedString),
    Loaded(Vec<SteamChoice>),
}

struct SteamImport {
    library: Entity<Library>,
    state: State,
    /// 未インストールのゲームを調べられなかったとき。
    owned_error: Option<SharedString>,
    shown: Shown,
    filter: Entity<TextInput>,
    list: UniformListScrollHandle,
    scroll: Scroll,
    _subscription: Subscription,
}

pub fn open_steam_import(library: Entity<Library>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| {
        let found = library.update(cx, |library, cx| library.find_steam_games(cx));
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this: &mut SteamImport, cx| this.loaded(found, cx))
                .ok();
        })
        .detach();
        SteamImport::new(library, window, cx)
    });
    open_dialog(form, window, cx);
}

impl SteamImport {
    fn new(library: Entity<Library>, window: &mut Window, cx: &mut Context<Self>) -> SteamImport {
        let filter = cx.new(|cx| {
            TextInput::new("steam-filter", "タイトルで絞り込む", window, cx)
                .placeholder("タイトルで絞り込む")
                .icon(Icon::Filter)
                .clearable()
        });
        let subscription = cx.subscribe(&filter, |this, _, _, cx| this.list_changed(cx));
        let list = UniformListScrollHandle::new();
        SteamImport {
            library,
            state: State::Loading,
            owned_error: None,
            shown: Shown::All,
            filter,
            scroll: Scroll::of(&list),
            list,
            _subscription: subscription,
        }
    }

    fn loaded(&mut self, found: anyhow::Result<SteamChoices>, cx: &mut Context<Self>) {
        self.state = match found {
            Ok(found) => {
                self.owned_error = found.owned_error.map(Into::into);
                State::Loaded(found.games)
            }
            Err(error) => State::Failed(format!("{error:#}").into()),
        };
        cx.notify();
    }

    fn list_changed(&mut self, cx: &mut Context<Self>) {
        self.scroll.jump_to(0.);
        cx.notify();
    }

    fn candidates(&self) -> &[SteamChoice] {
        match &self.state {
            State::Loaded(candidates) => candidates,
            _ => &[],
        }
    }

    fn selected(&self) -> usize {
        self.candidates().iter().filter(|item| item.chosen).count()
    }

    fn visible(&self, cx: &App) -> Vec<usize> {
        let query = search_key(self.filter.read(cx).text());
        let matches = |item: &SteamChoice| {
            self.shown.includes(&item.game) && search_key(&item.game.title).contains(&query)
        };
        let candidates = self.candidates();
        (0..candidates.len())
            .filter(|&ix| matches(&candidates[ix]))
            .collect()
    }

    fn check(&mut self, rows: &[usize], checked: bool, cx: &mut Context<Self>) {
        if let State::Loaded(candidates) = &mut self.state {
            for &ix in rows {
                candidates[ix].chosen = checked;
            }
        }
        cx.notify();
    }

    fn render_row(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let SteamChoice {
            game,
            chosen,
            hidden,
        } = &self.candidates()[ix];
        let checked = *chosen;
        let detail = match game.played_seconds {
            0 => String::new(),
            seconds => format_duration(seconds),
        };
        check_row(("steam-game", ix), game.title.clone().into(), checked, cx)
            .test_id(format!("steam-game-{}", game.appid))
            .on_click(cx.listener(move |this, _, _, cx| this.check(&[ix], !checked, cx)))
            .children(hidden.then(|| {
                div()
                    .id(("hidden", ix))
                    .flex_shrink_0()
                    .tooltip(tooltip("前に一覧から外したゲーム"))
                    .child(icon(Icon::Delete, 14.).text_color(theme.text_secondary))
            }))
            .child(
                div()
                    .caption()
                    .flex_shrink_0()
                    .text_color(theme.text_secondary)
                    .child(detail),
            )
            .into_any_element()
    }

    fn render_games(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let candidates = self.candidates();
        let count = |shown: Shown| {
            candidates
                .iter()
                .filter(|item| shown.includes(&item.game))
                .count()
        };
        let view = cx.entity();
        let tabs = segmented(
            "steam-shown",
            Shown::ALL.map(|shown| {
                Segment::new(shown.label())
                    .icon(shown.icon())
                    .count(count(shown))
            }),
            Shown::ALL
                .iter()
                .position(|&shown| shown == self.shown)
                .unwrap_or_default(),
            move |ix, _, cx| {
                view.update(cx, |this, cx| {
                    this.shown = Shown::ALL[ix];
                    this.list_changed(cx);
                });
            },
            cx,
        );
        let visible = self.visible(cx);
        let all_checked = !visible.is_empty() && visible.iter().all(|&ix| candidates[ix].chosen);
        let rows = visible.clone();
        let select_all = check_row("steam-all", "すべて選択".into(), all_checked, cx)
            .test_id("steam-all")
            .on_click(cx.listener(move |this, _, _, cx| this.check(&rows, !all_checked, cx)));

        // ダイアログ全体がウィンドウに収まる高さにする。
        let height = (window.viewport_size().height - px(430.)).clamp(px(120.), px(360.));
        let empty = visible.is_empty();
        let list = uniform_list(
            "steam-games",
            visible.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range
                    .filter_map(|row| visible.get(row).copied())
                    .map(|ix| this.render_row(ix, cx))
                    .collect::<Vec<_>>()
            }),
        );
        v_flex()
            .gap_1()
            .child(self.filter.clone())
            .child(h_flex().py_2().child(tabs))
            .child(select_all)
            .child(
                div()
                    .relative()
                    .h(height)
                    .border_t_1()
                    .border_color(theme(cx).divider)
                    .child(list.track_scroll(&self.list).size_full())
                    .child(self.scroll.driver())
                    .child(scrollbar("steam-games", &self.scroll))
                    .when(empty, |this| {
                        this.child(
                            message("条件に合うゲームがありません".into(), cx)
                                .absolute()
                                .inset_0(),
                        )
                    }),
            )
            .children(self.owned_error.clone().map(|error| {
                div()
                    .caption()
                    .text_color(theme(cx).text_secondary)
                    .child(format!(
                        "未インストールのゲームは調べられませんでした（{error}）"
                    ))
            }))
    }
}

fn check_row(
    id: impl Into<gpui::ElementId>,
    label: SharedString,
    checked: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let theme = theme(cx);
    let hover = theme.control;
    let ring = theme.focus_ring();
    h_flex()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(label.clone())
        .aria_toggled(match checked {
            true => Toggled::True,
            false => Toggled::False,
        })
        .tab_index(0)
        .cursor_pointer()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .pl_2()
        .pr_4()
        .gap_3()
        .rounded(px(theme.radius.control))
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.shadow(ring))
        .child(check_mark(checked, cx))
        .child(div().flex_1().min_w_0().truncate().child(label))
}

fn message(text: SharedString, cx: &App) -> gpui::Div {
    h_flex()
        .justify_center()
        .text_color(theme(cx).text_secondary)
        .child(text)
}

impl Form for SteamImport {
    const WIDTH: f32 = 560.;

    fn title(&self) -> SharedString {
        "Steamのゲームを追加".into()
    }

    fn submit_label(&self) -> SharedString {
        match self.selected() {
            0 => "追加".into(),
            count => format!("{count}本を追加").into(),
        }
    }

    fn submit_icon(&self) -> Icon {
        Icon::Add
    }

    fn can_submit(&self) -> bool {
        self.selected() > 0
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.filter.focus_handle(cx))
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let State::Loaded(choices) = &self.state else {
            return false;
        };
        let count = self.library.update(cx, |library, cx| {
            let count = library.import_steam(choices, cx);
            library.catch_up_with_steam(cx);
            count
        });
        if count > 0 {
            let text = format!("{count}本を追加しました");
            show_toast(Toast::new(Severity::Success, text), cx);
        }
        true
    }
}

impl Render for SteamImport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = match &self.state {
            State::Loading => "Steamのゲームを探しています…".into(),
            State::Failed(error) => error.clone(),
            State::Loaded(games) if games.is_empty() => "追加できるゲームはもうありません".into(),
            State::Loaded(_) => return self.render_games(window, cx).into_any_element(),
        };
        message(text, cx).h(px(240.)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::ui::tests::Ui;

    fn game(appid: u32, title: &str, installed: bool) -> SteamGame {
        SteamGame {
            appid,
            title: title.into(),
            install_dir: installed.then(|| format!(r"C:\Steam\{appid}").into()),
            cover: None,
            played_seconds: 0,
            last_played: None,
        }
    }

    #[gpui::test]
    async fn chooses_installed_games_unless_they_were_removed_before(cx: &mut TestAppContext) {
        let mut ui = Ui::open(cx, &[]).await;
        let library = ui.library_entity();
        let found = [
            game(1, "Alpha", true),
            game(2, "Beta", false),
            game(3, "ガンマ", false),
            game(4, "Delta", true),
            game(5, "Epsilon", true),
        ];
        // 前に一覧へ加えて、削除したゲーム。
        library.update(&mut ui.cx, |library, cx| {
            let choices = library.steam_choices(&found[3..4]);
            assert_eq!(library.import_steam(&choices, cx), 1);
            library.delete_game(1, cx);
        });
        let form = ui.cx.update(|window, cx| {
            let form = cx.new(|cx| SteamImport::new(library.clone(), window, cx));
            open_dialog(form.clone(), window, cx);
            form
        });
        assert!(!form.read_with(&ui.cx, |form, _| form.can_submit()));
        form.update(&mut ui.cx, |form, cx| {
            let games = form.library.read(cx).steam_choices(&found);
            let owned_error = None;
            form.loaded(Ok(SteamChoices { games, owned_error }), cx);
        });
        let chosen = form.read_with(&ui.cx, |form, _| {
            let chosen = form.candidates().iter().filter(|item| item.chosen);
            chosen.map(|item| item.game.appid).collect::<Vec<_>>()
        });
        assert_eq!(chosen, [1, 5], "削除したゲームは、選ばれた状態にしない");
        ui.click("steam-game-5");

        // 絞り込んだときの「すべて選択」は、見えているものだけに効く。
        ui.type_into("steam-filter", "がんま");
        assert!(!ui.exists("steam-game-2"));
        ui.click("steam-all");
        ui.click("ok");
        let titles = ui.library(|library| {
            let titles = library.games().iter().map(|game| game.title.clone());
            titles.collect::<Vec<_>>()
        });
        assert_eq!(titles, ["Alpha", "ガンマ"]);
        // 自分で外したゲームは、更新しても勝手に加わらない。
        library.update(&mut ui.cx, |library, cx| {
            library.apply_steam(&found, &Default::default(), cx)
        });
        assert_eq!(ui.library(|library| library.games().len()), 2);
    }
}
