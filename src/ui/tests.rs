//! 画面を実際に描画し、クリックと入力で主要な操作をたどる。

use std::path::PathBuf;
use std::time::Duration;

// `*` で読み込むと、標準の `#[test]` が隠れてコンパイルできなくなる。
use gpui::{
    AppContext as _, Bounds, Entity, KeyUpEvent, Keystroke, Modifiers, MouseButton, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, WindowBounds, WindowOptions, point, px, size,
};

use super::AppView;
use super::components::layers::contains_focus;
use super::theme::{styles, theme};
use crate::app::Library;
use crate::data::steam::Record;
use crate::data::store::tests::{TestStore, input, played};
use crate::domain::{
    FoundAnime, Game, ListView, Motion, Play, SortKey, Status, SteamGame, Subject, WatchStatus,
    day_of, now,
};

pub struct Ui {
    pub cx: VisualTestContext,
    view: Entity<AppView>,
    _data: TestStore,
}

impl Ui {
    pub async fn open(cx: &mut TestAppContext, titles: &[&str]) -> Ui {
        let mut data = TestStore::new();
        let store = data.store.take().unwrap();
        for title in titles {
            store.add_game(&input(title)).unwrap();
        }
        store.set_setting("theme", "dark").unwrap();
        let opening = cx.update(|cx| {
            let library = Library::with_store(store, cx).unwrap();
            let settings = library.read(cx).settings().clone();
            super::init(&settings, cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1240.), px(820.)),
                })),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                cx.new(|cx| AppView::new(library, window, cx))
            })
        });
        let window = opening.await.unwrap();
        let view = window.root(cx).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        Ui {
            cx,
            view,
            _data: data,
        }
    }

    fn bounds(&mut self, id: &str) -> Option<Bounds<gpui::Pixels>> {
        self.cx.run_until_parked();
        self.cx
            .debug_bounds(Box::leak(id.to_owned().into_boxed_str()))
    }

    pub fn place(&mut self, id: &str) -> Bounds<gpui::Pixels> {
        self.bounds(id).unwrap_or_else(|| panic!("{id} がない"))
    }

    pub fn exists(&mut self, id: &str) -> bool {
        self.bounds(id).is_some()
    }

    /// 画面の下に隠れているものは、スクロールして出してから押す。
    pub fn click(&mut self, id: &str) {
        let mut bounds = self.bounds(id).unwrap_or_else(|| panic!("{id} がない"));
        let window = self.cx.update(|window, _| window.viewport_size());
        let below = bounds.bottom() + px(16.) - window.height;
        if below > px(0.) {
            self.cx.simulate_event(ScrollEvent {
                position: point(window.width - px(40.), window.height / 2.),
                delta: ScrollDelta::Pixels(point(px(0.), -below)),
                ..Default::default()
            });
            bounds = self.bounds(id).unwrap();
        }
        self.cx
            .simulate_click(bounds.center(), Modifiers::default());
        self.cx.run_until_parked();
    }

    pub fn right_click(&mut self, id: &str) {
        let position = self.bounds(id).unwrap().center();
        self.cx
            .simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
        self.cx
            .simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
        self.cx.run_until_parked();
    }

    /// `id` をつかんで、`to` の上で放す。
    pub fn drag(&mut self, id: &str, to: &str) {
        let (from, to) = (self.bounds(id).unwrap(), self.bounds(to).unwrap());
        let (from, to) = (from.center(), to.center());
        let none = Modifiers::default();
        self.cx.simulate_mouse_down(from, MouseButton::Left, none);
        for step in 1..=4 {
            let at = from + (to - from) * (step as f32 / 4.);
            self.cx.simulate_mouse_move(at, MouseButton::Left, none);
            self.cx.run_until_parked();
        }
        self.cx.simulate_mouse_up(to, MouseButton::Left, none);
        self.cx.run_until_parked();
    }

    /// 見えているゲームを、左上から順に並べたもの。
    fn shown(&mut self) -> Vec<i64> {
        let ids: Vec<i64> = self.library(|library| library.games().iter().map(|g| g.id).collect());
        let mut places: Vec<_> = ids
            .into_iter()
            .filter_map(|id| Some((self.bounds(&format!("game-{id}"))?.origin, id)))
            .collect();
        places.sort_by(|(a, _), (b, _)| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        places.into_iter().map(|(_, id)| id).collect()
    }

    pub fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub fn type_into(&mut self, id: &str, text: &str) {
        self.click(id);
        self.press("ctrl-a");
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    pub fn library<R>(&mut self, read: impl FnOnce(&Library) -> R) -> R {
        self.view
            .read_with(&self.cx, |view, cx| read(view.library.read(cx)))
    }

    pub fn library_entity(&mut self) -> Entity<Library> {
        self.view
            .read_with(&self.cx, |view, _| view.library.clone())
    }

    fn memos(&mut self, game_id: i64) -> Vec<String> {
        let library = self.library_entity();
        let memos = library.update(&mut self.cx, |library, cx| {
            library.memos(Subject::Game(game_id), cx)
        });
        let memos = memos.unwrap().into_iter();
        memos.map(|memo| memo.text).collect()
    }

    fn only_game(&mut self) -> Game {
        self.library(|library| {
            assert_eq!(library.games().len(), 1);
            library.games()[0].clone()
        })
    }
}

#[gpui::test]
async fn adds_a_game_and_requires_a_title(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &[]).await;
    ui.click("welcome-add");
    ui.click("ok");
    assert!(ui.exists("form-title"), "エラー時は閉じない");
    assert!(ui.library(|library| library.games().is_empty()));

    ui.type_into("form-title", "ゼルダの伝説");
    ui.type_into("form-exe", r"C:\no\such.exe");
    ui.click("ok");
    assert!(ui.library(|library| library.games().is_empty()));

    let exe = std::env::current_exe().unwrap();
    ui.type_into("form-exe", &format!("\"{}\"", exe.display()));
    // 入力欄でEnterを押しても保存できる。
    ui.press("enter");
    assert!(!ui.exists("form-title"));
    let game = ui.only_game();
    assert_eq!(game.title, "ゼルダの伝説");
    assert_eq!(game.exe_path, Some(exe));
    assert!(ui.exists("game-1"));
}

#[gpui::test]
async fn records_status_memo_and_session(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["A"]).await;
    ui.click("game-1");
    ui.click("game-status");
    ui.click("menu-クリア");
    assert_eq!(ui.only_game().status, Status::Cleared);
    // 4つ目の星の、左半分。
    ui.click("rating-7");
    assert_eq!(ui.only_game().rating.value(), 3.5);
    ui.click("rating-7");
    assert_eq!(ui.only_game().rating.value(), 0.);
    ui.click("rating-8");
    ui.press("right");
    assert_eq!(ui.only_game().rating.value(), 4.5);

    // 中央をクリックすると、およそ半分になる。

    ui.type_into("memo", "第3章まで");
    ui.click("save-memo");
    assert_eq!(ui.memos(1), ["第3章まで"]);

    ui.click("add-session");
    ui.type_into("form-hours", "x");
    ui.click("ok");
    assert_eq!(ui.only_game().total_seconds, 0);
    ui.type_into("form-hours", "0");
    ui.type_into("form-minutes", "45");
    ui.click("ok");
    assert!(!ui.exists("form-hours"));
    assert_eq!(ui.only_game().total_seconds, 45 * 60);
}

#[gpui::test]
async fn deleted_records_can_be_restored(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["A"]).await;
    let library = ui.library_entity();
    library.update(&mut ui.cx, |library, cx| {
        library.prepare(cx, |store| {
            store.add_manual_session(1, &played(now() - 7200, 3600, "ボス戦"))?;
            store.add_memo(Subject::Game(1), now(), "第2章")
        });
    });
    ui.click("game-1");
    ui.click("delete-session-1");
    assert_eq!(ui.only_game().total_seconds, 0);
    ui.click("toast-action-0");
    assert_eq!(ui.only_game().total_seconds, 3600);

    ui.click("delete-log-1");
    ui.click("toast-action-1");
    assert_eq!(ui.memos(1), ["第2章"]);
}

#[gpui::test]
async fn edits_and_deletes_a_game(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["A"]).await;
    ui.click("game-1");
    ui.click("detail-more");
    ui.click("menu-編集");
    ui.type_into("form-title", "B");
    ui.click("ok");
    assert_eq!(ui.only_game().title, "B");

    // 確認ではキャンセルが選ばれているので、Enterを押しても消えない。
    ui.click("detail-more");
    ui.click("menu-削除");
    ui.press("enter");
    let keystroke = Keystroke::parse("enter").unwrap();
    ui.cx.simulate_event(KeyUpEvent { keystroke });
    assert!(!ui.exists("ok"));
    assert_eq!(ui.only_game().title, "B");

    ui.click("detail-more");
    ui.click("menu-削除");
    ui.click("ok");
    assert!(ui.library(|library| library.games().is_empty()));
    assert!(ui.exists("welcome-add"), "一覧へ戻る");
}

#[gpui::test]
async fn filters_by_status_and_finds_by_title(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["Alpha", "Beta"]).await;
    assert!(ui.exists("game-1") && ui.exists("game-2"));
    ui.right_click("game-1");
    ui.click("menu-中断");
    ui.click("status");
    ui.click("menu-中断");
    assert!(ui.exists("game-1") && !ui.exists("game-2"));
    ui.click("status");
    ui.click("menu-すべて");
    assert!(ui.exists("game-2"));

    ui.click("search");
    ui.cx.simulate_input("ｂｅｔ");
    ui.click("palette-0");
    let view = ui.view.clone();
    let id = view.read_with(&ui.cx, |view, cx| view.games.read(cx).detail_id(cx));
    assert_eq!(id, Some(2));
}

#[gpui::test]
async fn refreshing_adds_installed_games_but_not_deleted_ones(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &[]).await;
    let game = |appid: u32, title: &str, installed: bool| SteamGame {
        appid,
        title: title.into(),
        install_dir: installed.then(|| format!(r"C:\Steam\{appid}").into()),
        cover: None,
        played_seconds: 60,
        last_played: None,
    };
    let found = [game(1, "A", true), game(2, "B", false)];
    let plays = [Play {
        appid: 1,
        started_at: 1_000,
        ended_at: 1_060,
    }];
    let library = ui.library_entity();
    let refresh = |ui: &mut Ui| {
        library.update(&mut ui.cx, |library, cx| {
            let record = Record {
                plays: plays.to_vec(),
                ..Default::default()
            };
            library.apply_steam(&found, &record, cx);
        });
        ui.library(|library| library.games().len())
    };
    assert_eq!(refresh(&mut ui), 1);
    assert_eq!(refresh(&mut ui), 1);
    let sessions = library.update(&mut ui.cx, |library, cx| library.sessions(1, cx));
    assert_eq!(
        sessions.unwrap().len(),
        1,
        "追加したゲームの、前のプレイも取り込む"
    );
    library.update(&mut ui.cx, |library, cx| library.delete_game(1, cx));
    assert_eq!(refresh(&mut ui), 0, "削除したゲームは戻さない");
    // 自分で選んで加え直せば、また更新の対象になる。
    library.update(&mut ui.cx, |library, cx| {
        let mut choices = library.steam_choices(&found[..1]);
        assert!(choices[0].hidden && !choices[0].chosen);
        choices[0].chosen = true;
        library.import_steam(&choices, cx);
        library.prepare(cx, |store| store.delete_game(2));
    });
    assert_eq!(refresh(&mut ui), 1);
}

#[gpui::test]
async fn table_sorts_by_its_header(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["Beta", "Alpha"]).await;
    ui.click("more");
    ui.click("menu-表で表示");
    assert_eq!(
        ui.library(|library| library.settings().view),
        ListView::Table
    );
    let mut first_is_beta = || {
        let (beta, alpha) = (ui.bounds("game-1").unwrap(), ui.bounds("game-2").unwrap());
        let result = beta.top() < alpha.top();
        ui.click("column-タイトル");
        result
    };
    let _ = first_is_beta();
    assert!(!first_is_beta(), "五十音順");
    assert!(first_is_beta(), "もう一度押すと逆順");
}

#[gpui::test]
async fn games_are_rearranged_by_dragging(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["A", "B", "C", "D"]).await;
    ui.click("sort");
    ui.click("menu-タイトル順");
    assert_eq!(ui.shown(), [1, 2, 3, 4]);
    ui.drag("game-4", "game-2");
    assert_eq!(ui.shown(), [1, 4, 2, 3]);
    let sort = |ui: &mut Ui| ui.library(|library| library.settings().sort);
    assert_eq!(sort(&mut ui), SortKey::Manual);
    let view = ui.view.clone();
    let opened = view.read_with(&ui.cx, |view, cx| view.games.read(cx).detail_id(cx));
    assert_eq!(opened, None, "放しても、詳細は開かない");

    ui.click("toast-action-0");
    assert_eq!(ui.shown(), [1, 2, 3, 4]);
    assert_eq!(sort(&mut ui), SortKey::Title);

    // 絞り込んだまま並べ替えても、見えていないゲームは動かない。
    ui.drag("game-1", "game-4");
    assert_eq!(ui.shown(), [2, 3, 4, 1]);
    for id in [2, 1] {
        ui.right_click(&format!("game-{id}"));
        ui.click("menu-中断");
    }
    ui.click("status");
    ui.click("menu-中断");
    ui.drag("game-1", "game-2");
    assert_eq!(ui.shown(), [1, 2]);
    ui.click("status");
    ui.click("menu-すべて");
    assert_eq!(ui.shown(), [1, 3, 4, 2]);

    // 表でも同じ。
    ui.click("more");
    ui.click("menu-表で表示");
    ui.drag("game-2", "game-1");
    assert_eq!(ui.shown(), [2, 1, 3, 4]);
}

#[gpui::test]
async fn the_wheel_scrolls_and_covers_under_the_header_cannot_be_clicked(cx: &mut TestAppContext) {
    let titles: Vec<String> = (0..40).map(|ix| format!("G{ix:02}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut ui = Ui::open(cx, &titles).await;
    ui.click("sort");
    ui.click("menu-タイトル順");
    let top = |ui: &mut Ui| ui.bounds("game-1").unwrap().top();
    let before = top(&mut ui);
    let middle = ui.bounds("game-1").unwrap().center();
    ui.cx.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Lines(point(0., -3.)),
        ..Default::default()
    });
    assert_eq!(before - top(&mut ui), px(108.));
    // 見出しの、何もないところ。
    let row = ui.bounds("status").unwrap();
    let under = point(row.right() + px(60.), row.center().y);
    ui.cx.simulate_click(under, Modifiers::default());
    ui.cx.run_until_parked();
    assert!(!ui.exists("back"), "見出しの下のカバーは開かない");
}

#[gpui::test]
async fn works_without_a_mouse(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["Alpha", "Beta", "Gamma"]).await;
    ui.press("ctrl-k");
    ui.cx.simulate_input("gam");
    ui.press("enter");
    assert!(ui.exists("back") && !ui.exists("palette-input"));
    let id = |ui: &mut Ui| {
        let view = ui.view.clone();
        view.read_with(&ui.cx, |view, cx| view.games.read(cx).detail_id(cx))
    };
    assert_eq!(id(&mut ui), Some(3));
    ui.press("alt-left");
    assert_eq!(id(&mut ui), None);

    // サイドバーの3つ、検索、見出し、並び順、プレイ記録、更新、その他の次が一覧。
    ui.click("nav-0");
    ui.press("tab tab tab tab tab tab tab tab tab tab right enter");
    assert_eq!(id(&mut ui), Some(2));

    // ダイアログの中では、Tabで外へ出ない。
    ui.press("alt-left ctrl-n");
    assert!(ui.exists("form-title"));
    for _ in 0..30 {
        ui.press("tab");
        assert!(ui.cx.update(|window, cx| contains_focus(window, cx)));
    }
    ui.press("ctrl-k");
    assert!(!ui.exists("palette-input"), "ダイアログは重ねない");
    ui.press("escape");
    assert!(!ui.exists("form-title"));
}

#[gpui::test]
async fn each_style_has_its_own_colors(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &[]).await;
    let look = |ui: &mut Ui| {
        ui.cx
            .update(|_, cx| (theme(cx).style.key.clone(), theme(cx).color.to_owned()))
    };
    assert_eq!(look(&mut ui).1, "dark", "前のバージョンの設定を使う");
    ui.click("nav-2");
    // どのスタイルでも、そのスタイルの色だけを選べる。
    for style in styles() {
        ui.click("theme-style");
        ui.click(&format!("menu-{}", style.name));
        if style.palettes.len() == 1 {
            assert!(!ui.exists("theme-color"), "1つしかない色は選ばせない");
            assert_eq!(look(&mut ui).1, style.palettes[0].key);
            continue;
        }
        for palette in &style.palettes {
            ui.click("theme-color");
            ui.click(&format!("menu-{}", palette.name));
            assert_eq!(look(&mut ui), (style.key.clone(), palette.key.clone()));
        }
    }
    // スタイルを戻すと、そのスタイルで選んでいた色に戻る。
    for style in styles() {
        ui.click("theme-style");
        ui.click(&format!("menu-{}", style.name));
        let last = &style.palettes.last().unwrap().key;
        assert_eq!(look(&mut ui), (style.key.clone(), last.clone()));
    }
    ui.click("motion");
    ui.click("menu-オフ");
    assert_eq!(ui.library(|library| library.settings().motion), Motion::Off);
    ui.click("nav-0");
    assert!(ui.exists("welcome-add"));
}

#[gpui::test]
async fn records_of_all_games_lead_to_each_game(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["A", "B"]).await;
    let library = ui.library_entity();
    // 日付が変わる前後に試しても、同じ日に入る時刻。
    let noon = |days_ago: i64| {
        let day = day_of(now() - days_ago * 24 * 3600);
        let noon = day.and_hms_opt(12, 0, 0).unwrap();
        noon.and_local_timezone(chrono::Local).unwrap().timestamp()
    };
    library.update(&mut ui.cx, |library, cx| {
        library.prepare(cx, |store| {
            store.add_manual_session(1, &played(noon(3), 600, ""))?;
            store.add_manual_session(2, &played(noon(3), 1200, ""))?;
            store.add_manual_session(1, &played(noon(10), 600, ""))
        });
    });
    ui.click("activity");
    assert!(ui.exists("played-1") && ui.exists("played-2"), "最後の日");
    let view = ui.view.clone();
    ui.click("played-2");
    let id = |ui: &mut Ui| view.read_with(&ui.cx, |view, cx| view.games.read(cx).detail_id(cx));
    assert_eq!(id(&mut ui), Some(2));
    ui.click("back");
    assert_eq!(id(&mut ui), None);
    assert!(ui.exists("played-2"), "開いた元の画面へ戻る");
    ui.click("back");
    assert!(ui.exists("game-1") && !ui.exists("year"));
    ui.click("game-1");
    assert_eq!(id(&mut ui), Some(1));
    ui.click("back");
    assert_eq!(id(&mut ui), None);
}

#[gpui::test]
async fn dropping_an_exe_opens_a_filled_form(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &[]).await;
    let library = ui.library_entity();
    ui.cx.update(|window, cx| {
        let exe = Some(PathBuf::from(r"C:\Games\Celeste.exe"));
        super::games::open_add_form(library, exe, window, cx);
    });
    ui.click("ok");
    assert!(ui.exists("form-title"), "存在しないexeなので保存しない");
    ui.type_into("form-exe", "");
    ui.press("backspace enter");
    assert_eq!(ui.only_game().title, "Celeste");
}

#[gpui::test]
async fn resting_on_a_cover_shows_its_details(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &["ゲームA", "ゲームB"]).await;
    let none = Modifiers::default();
    let hover = |ui: &mut Ui, id: &str| {
        let center = ui.bounds(id).unwrap().center();
        ui.cx.simulate_mouse_move(center, None, none);
        ui.cx.run_until_parked();
    };
    let wait = |ui: &mut Ui, ms| {
        ui.cx.executor().advance_clock(Duration::from_millis(ms));
        ui.cx.run_until_parked();
    };
    hover(&mut ui, "game-1");
    wait(&mut ui, 200);
    assert!(!ui.exists("peek"), "通り過ぎただけでは出さない");
    wait(&mut ui, 500);
    let (cover, peek) = (ui.bounds("game-1").unwrap(), ui.bounds("peek").unwrap());
    assert!(peek.left() >= cover.right(), "カバーに重ねない");
    hover(&mut ui, "search");
    assert!(!ui.exists("peek"));

    hover(&mut ui, "game-2");
    wait(&mut ui, 700);
    assert!(ui.exists("peek"));
    ui.click("game-2");
    assert!(!ui.exists("peek"), "開いたら消える");
    wait(&mut ui, 2000);
    assert!(!ui.exists("peek"));
}

#[gpui::test]
async fn anime_is_recorded_episode_by_episode(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &[]).await;
    ui.click("nav-1");
    ui.click("welcome-anime");
    ui.press("escape");
    let library = ui.library_entity();
    let found = FoundAnime {
        anilist_id: 1,
        title: "アニメA".into(),
        thumbnail_url: String::new(),
        cover_url: String::new(),
        format: "TV",
        episodes: Some(3),
        minutes: Some(24),
        season: "2026年秋".into(),
        studio: "スタジオ".into(),
    };
    library.update(&mut ui.cx, |library, cx| {
        assert_eq!(library.add_anime(std::slice::from_ref(&found), cx), 1);
        assert_eq!(library.add_anime(&[found], cx), 0, "二重には加えない");
    });
    let state =
        |ui: &mut Ui| ui.library(|library| (library.anime()[0].watched, library.anime()[0].status));
    ui.click("anime-1");
    ui.click("watched");
    assert_eq!(state(&mut ui), (1, WatchStatus::Watching));
    ui.click("episode-more");
    ui.click("episode-less");
    assert_eq!(state(&mut ui), (1, WatchStatus::Watching));
    ui.click("anime-status");
    ui.click("menu-見終わった");
    assert_eq!(state(&mut ui), (3, WatchStatus::Finished));
    ui.click("watched");
    assert_eq!(state(&mut ui).0, 3, "最後まで見たら、もう増えない");
    ui.type_into("memo", "よかった");
    ui.click("save-memo");
    let subject = Subject::Anime(1);
    let memos = library.update(&mut ui.cx, |library, cx| library.memos(subject, cx));
    assert_eq!(memos.unwrap()[0].text, "よかった");

    // ゲームと同じボードを持つ。
    ui.click("open-board");
    ui.click("board-pin");
    ui.click("menu-メモ");
    ui.type_into("board-text", "3話の伏線");
    ui.click("ok");
    let board = library.update(&mut ui.cx, |library, cx| library.board(subject, cx));
    assert_eq!(board.unwrap().items.len(), 1);
    ui.press("alt-left");
    assert!(
        !ui.exists("board") && ui.exists("watched"),
        "ボードから詳細へ戻る"
    );

    ui.click("back");
    ui.click("anime-activity");
    assert!(ui.exists("played-1"), "今日見たものとして出る");
    ui.press("alt-left");
    ui.click("anime-1");
    ui.click("anime-more");
    ui.click("menu-削除");
    ui.click("ok");
    assert!(ui.library(|library| library.anime().is_empty()));
    assert!(ui.exists("welcome-anime"));
}

/// 正しい入力は、Windowsに鍵を保存して通信を始めるので、ここでは試さない。
#[gpui::test]
async fn riot_needs_an_id_and_a_key(cx: &mut TestAppContext) {
    let mut ui = Ui::open(cx, &[]).await;
    ui.click("nav-2");
    ui.click("riot");
    ui.type_into("riot-id", "名前だけ");
    ui.click("ok");
    assert!(ui.exists("riot-id"), "直すまで閉じない");
    ui.type_into("riot-id", "名前#JP1");
    ui.type_into("riot-key", "鍵ではない文字");
    ui.click("ok");
    assert!(ui.exists("riot-id"));
    assert!(ui.library(|library| library.riot_id().is_none()));
}
