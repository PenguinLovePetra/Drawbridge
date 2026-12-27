//! 画面が共有するアプリの状態と、画面からできる操作のすべて。
//!
//! 画面は、ここの値を読み、ここの操作を呼ぶだけにする。保存先やSteamのファイルには触らない。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::NaiveDate;
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Task};
use sysinfo::System;

use super::check::{GameField, Rejected, SessionField, check_game, check_session};
use super::riot::RiotImport;
use super::tracker::{self, Event, Tracker};
use crate::data::processes::{self, Process};
use crate::data::steam::Record;
use crate::data::store::{self, Store};
use crate::data::{launch, steam};
use crate::domain::{
    Activity, Anime, Game, GameInput, Memo, Session, SessionInput, Settings, Stars, Status,
    SteamChoice, SteamChoices, SteamGame, Subject, choices, day_of, now,
};

/// Steamから取り込むとき、同時に変換するカバー画像の数。
const COVERS_AT_ONCE: usize = 8;

pub enum LibraryEvent {
    SessionStarted {
        title: String,
    },
    SessionEnded {
        title: String,
        seconds: i64,
    },
    /// Steamの情報を読み直した。追加した本数、プレイ時間が変わった本数、加えた履歴の件数。
    Refreshed {
        added: usize,
        updated: usize,
        plays: usize,
    },
    /// Drawbridgeを閉じていた間などのプレイを、Steamの記録から履歴に加えた。
    PlaysImported(usize),
    /// Riot Gamesの対戦を履歴に加えた。
    MatchesImported(usize),
    Error(String),
}

pub struct Library {
    store: Store,
    games: Vec<Game>,
    pub(super) anime: Vec<Anime>,
    pub(super) riot: RiotImport,
    settings: Settings,
    tracker: Tracker,
    /// 5秒ごとの確認で同じエラーを出し続けないための印。
    tracking_failed: bool,
    refreshing: bool,
    _tracking: Task<()>,
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    pub fn open(cx: &mut App) -> Result<Entity<Library>> {
        let library = Library::with_store(Store::open_default()?, cx)?;
        library.update(cx, |library, cx| {
            library.catch_up_with_steam(cx);
            library.import_from_riot(false, cx);
            library.find_riot_covers(cx);
        });
        Ok(library)
    }

    pub fn with_store(store: Store, cx: &mut App) -> Result<Entity<Library>> {
        let tracker = Tracker::new(&store, now())?;
        let (games, anime) = (store.games()?, store.anime()?);
        let settings = Settings::load(&store.settings()?);
        let system = System::new()?;
        Ok(cx.new(|cx| Library {
            store,
            games,
            anime,
            riot: RiotImport::default(),
            settings,
            tracker,
            tracking_failed: false,
            refreshing: false,
            _tracking: Library::watch_processes(system, cx),
        }))
    }

    fn watch_processes(mut system: System, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let processes;
                (system, processes) = cx
                    .background_executor()
                    .spawn(async move {
                        let processes = processes::list_processes(&mut system);
                        (system, processes)
                    })
                    .await;
                if this
                    .update(cx, |library, cx| library.track(&processes, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(tracker::POLL_INTERVAL).await;
            }
        })
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    pub fn game(&self, id: i64) -> Option<&Game> {
        self.games.iter().find(|game| game.id == id)
    }

    pub fn is_running(&self, game_id: i64) -> bool {
        self.tracker.is_active(game_id)
    }

    pub fn active_session(&self, game_id: i64) -> Option<i64> {
        self.tracker.active_session(game_id)
    }

    /// DBを変更し、一覧を読み直して画面に反映する。失敗は通知として表示される。
    pub(super) fn edit<T>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Store) -> Result<T>,
    ) -> Option<T> {
        let result = change(&self.store).and_then(|value| {
            self.games = self.store.games()?;
            self.anime = self.store.anime()?;
            Ok(value)
        });
        cx.notify();
        self.report(result, cx)
    }

    pub(super) fn report<T>(&self, result: Result<T>, cx: &mut Context<Self>) -> Option<T> {
        result
            .map_err(|error| cx.emit(LibraryEvent::Error(format!("{error:#}"))))
            .ok()
    }

    /// 読むだけのもの。読めなかったら、通知を出して `None` を返す。
    pub(super) fn read<T>(
        &self,
        cx: &mut Context<Self>,
        read: impl FnOnce(&Store) -> Result<T>,
    ) -> Option<T> {
        self.report(read(&self.store), cx)
    }

    pub(super) fn store(&self) -> &Store {
        &self.store
    }

    // ---- 設定 ----

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// 変わった項目だけを保存する。
    pub fn change_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.entries();
        change(&mut self.settings);
        let changed = self.settings.entries().into_iter().zip(before);
        let saved = changed
            .filter(|(new, old)| new != old)
            .try_for_each(|((key, value), _)| self.store.set_setting(key, &value));
        self.report(saved, cx);
        cx.notify();
    }

    /// データを置いているフォルダ。
    pub fn data_dir(&self) -> &Path {
        self.store.dir()
    }

    // ---- ゲーム ----

    /// `id` がなければ新しく加える。
    pub fn save_game(
        &mut self,
        id: Option<i64>,
        input: &GameInput,
        cover: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Result<(), Rejected<GameField>> {
        let known = id.and_then(|id| self.game(id));
        let has_launcher = known.is_some_and(Game::has_launcher);
        check_game(input, cover.as_deref(), has_launcher)?;
        let saved = self.edit(cx, |store| match id {
            Some(id) => store.update_game(id, input).map(|()| id),
            None => store.add_game(input),
        });
        let id = saved.ok_or(Rejected::NotSaved)?;
        if let Some(cover) = cover {
            self.set_cover(id, cover, cx);
        }
        Ok(())
    }

    pub fn set_status(&mut self, id: i64, status: Status, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.set_status(id, status));
    }

    pub fn set_rating(&mut self, id: i64, rating: Stars, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.set_rating(id, rating));
    }

    /// 自分で並べた順番。ゲームのidと順番の組。保存できたら `true`。
    pub fn arrange(&mut self, positions: &[(i64, i64)], cx: &mut Context<Self>) -> bool {
        self.edit(cx, |store| store.set_positions(positions))
            .is_some()
    }

    /// Windowsは、起動の途中でこのアプリのウィンドウにもメッセージを送ってくる。画面のスレッドで
    /// 起動すると、状態を書き換えている最中に描画が割り込んで異常終了するので、裏で行う。
    pub fn launch(&self, id: i64, cx: &mut Context<Self>) {
        let Some(game) = self.game(id).cloned() else {
            return;
        };
        let launched = cx
            .background_executor()
            .spawn(async move { launch::launch(&game) });
        cx.spawn(async move |this, cx| {
            let launched = launched.await;
            this.update(cx, |library, cx| library.report(launched, cx))
                .ok();
        })
        .detach();
    }

    pub fn delete_game(&mut self, id: i64, cx: &mut Context<Self>) {
        let known = self.game(id).map(|game| (game.steam_appid, game.riot));
        let (appid, riot) = known.unwrap_or_default();
        if self.edit(cx, |store| store.delete_game(id)).is_some() {
            self.tracker.forget(id);
            if riot.is_some() {
                self.riot = RiotImport::default();
            }
            // 更新したときに、また現れないようにする。
            self.change_settings(cx, |settings| {
                settings.hidden.extend(appid);
                settings.riot_titles.retain(|&title| Some(title) != riot);
            });
        }
    }

    // ---- プレイ記録とメモ ----

    /// 新しい順。
    pub fn sessions(&self, game_id: i64, cx: &mut Context<Self>) -> Option<Vec<Session>> {
        self.read(cx, |store| store.sessions(game_id))
    }

    /// すべてのゲームの、日ごとの記録。
    pub fn activity(&self, cx: &mut Context<Self>) -> Option<Activity> {
        self.read(cx, Store::plays).map(Activity::new)
    }

    pub fn add_session(
        &mut self,
        game_id: i64,
        input: &SessionInput,
        cx: &mut Context<Self>,
    ) -> Result<(), Rejected<SessionField>> {
        check_session(input)?;
        self.edit(cx, |store| store.add_manual_session(game_id, input))
            .ok_or(Rejected::NotSaved)
    }

    /// 削除できたら `true`。
    pub fn delete_session(&mut self, id: i64, cx: &mut Context<Self>) -> bool {
        self.edit(cx, |store| store.delete_session(id)).is_some()
    }

    pub fn restore_session(&mut self, game_id: i64, session: &Session, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.restore_session(game_id, session));
    }

    /// 新しい順。
    pub fn memos(&self, subject: Subject, cx: &mut Context<Self>) -> Option<Vec<Memo>> {
        self.read(cx, |store| store.memos(subject))
    }

    /// 保存できたら `true`。
    pub fn add_memo(&mut self, subject: Subject, text: &str, cx: &mut Context<Self>) -> bool {
        self.edit(cx, |store| store.add_memo(subject, now(), text))
            .is_some()
    }

    /// 削除できたら `true`。
    pub fn delete_memo(&mut self, subject: Subject, id: i64, cx: &mut Context<Self>) -> bool {
        self.edit(cx, |store| store.delete_memo(subject, id))
            .is_some()
    }

    pub fn restore_memo(&mut self, subject: Subject, memo: &Memo, cx: &mut Context<Self>) {
        self.edit(cx, |store| {
            store.add_memo(subject, memo.created_at, &memo.text)
        });
    }

    /// Steamの実績を解除した日。実績のないゲームも多いので、読めなければ空にする。
    pub fn achievement_days(&self, game_id: i64, cx: &App) -> Task<BTreeSet<NaiveDate>> {
        let Some(appid) = self.game(game_id).and_then(|game| game.steam_appid) else {
            return Task::ready(BTreeSet::new());
        };
        cx.background_executor().spawn(async move {
            let times = steam::achievement_times(appid).unwrap_or_default();
            times.into_iter().map(day_of).collect()
        })
    }

    // ---- Steam ----

    pub fn is_refreshing(&self) -> bool {
        self.refreshing || self.riot_progress().is_some()
    }

    /// ゲームの情報を、読める所すべてから読み直す。
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_from_steam(cx);
        self.import_from_riot(true, cx);
    }

    /// Steamの情報を読み直し、新しく入れたゲームを加え、プレイ時間を合わせる。
    pub fn refresh_from_steam(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.refreshing, true) {
            return;
        }
        cx.notify();
        let found = cx
            .background_executor()
            .spawn(async { anyhow::Ok((steam::library()?, steam::record()?)) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |library, cx| {
                library.refreshing = false;
                cx.notify();
                if let Some((found, record)) = library.report(found, cx) {
                    library.apply_steam(&found.games, &record, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn apply_steam(&mut self, found: &[SteamGame], record: &Record, cx: &mut Context<Self>) {
        let updated = self.edit(cx, |store| {
            found.iter().try_fold(0, |count, game| {
                let (seconds, last) = (game.played_seconds, game.last_played);
                Ok(count + usize::from(store.sync_steam_time(game.appid, seconds, last)?))
            })
        });
        let Some(updated) = updated else {
            return;
        };
        let mut new = self.steam_choices(found);
        new.retain(|choice| choice.chosen);
        let added = self.import_steam(&new, cx);
        let plays = self.edit(cx, |store| {
            sync_achievements(store, record)?;
            store.import_plays(&record.plays)
        });
        self.find_new_installs(cx);
        cx.emit(LibraryEvent::Refreshed {
            added,
            updated,
            plays: plays.unwrap_or_default(),
        });
    }

    /// 持っているSteamゲームのうち、まだ一覧にないもの。
    pub fn find_steam_games(&self, cx: &Context<Self>) -> Task<Result<SteamChoices>> {
        let found = cx.background_executor().spawn(async { steam::library() });
        cx.spawn(async move |this, cx| {
            let found = found.await?;
            Ok(SteamChoices {
                games: this.read_with(cx, |library, _| library.steam_choices(&found.games))?,
                owned_error: found.owned_error,
            })
        })
    }

    pub fn steam_choices(&self, found: &[SteamGame]) -> Vec<SteamChoice> {
        choices(found, &self.games, &self.settings.hidden)
    }

    /// 登録済みのゲームについて、Drawbridgeを閉じていた間のプレイを補う。
    pub fn catch_up_with_steam(&self, cx: &mut Context<Self>) {
        if self.games.iter().all(|game| game.steam_appid.is_none()) {
            return;
        }
        let record = cx.background_executor().spawn(async { steam::record() });
        cx.spawn(async move |this, cx| {
            // 頼まれて読むわけではないので、Steamが見つからなくてもエラーは出さない。
            let Ok(record) = record.await else {
                return;
            };
            this.update(cx, |library, cx| {
                let added = library.edit(cx, |store| {
                    for (&appid, time) in &record.playtimes {
                        store.sync_steam_time(appid, time.minutes * 60, time.last_played)?;
                    }
                    sync_achievements(store, &record)?;
                    store.import_plays(&record.plays)
                });
                if let Some(added) = added.filter(|&added| added > 0) {
                    cx.emit(LibraryEvent::PlaysImported(added));
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn set_cover(&self, id: i64, source: PathBuf, cx: &mut Context<Self>) {
        let covers_dir = self.store.covers_dir().to_owned();
        let copy = cx
            .background_executor()
            .spawn(async move { store::copy_cover(&covers_dir, id, &source) });
        cx.spawn(async move |this, cx| {
            let copy = copy.await;
            this.update(cx, |library, cx| {
                library.edit(cx, |store| store.replace_cover(id, &copy?));
            })
            .ok();
        })
        .detach();
    }

    /// 選んだSteamゲームを登録し、その本数を返す。
    ///
    /// 選ばなかったもののうち、インストールしてあるものは、更新したときにも勝手に加えない。
    pub fn import_steam(&mut self, choices: &[SteamChoice], cx: &mut Context<Self>) -> usize {
        if choices.is_empty() {
            return 0;
        }
        let imported = self.edit(cx, |store| {
            let mut covers = Vec::new();
            let mut count = 0;
            for SteamChoice { game, .. } in choices.iter().filter(|choice| choice.chosen) {
                if let Some(id) = store.import_steam_game(game)? {
                    count += 1;
                    covers.extend(game.cover.clone().map(|cover| (id, cover)));
                }
            }
            Ok((count, covers))
        });
        let Some((count, covers)) = imported else {
            return 0;
        };
        self.change_settings(cx, |settings| {
            for SteamChoice { game, chosen, .. } in choices {
                match chosen {
                    true => settings.hidden.remove(&game.appid),
                    false if game.install_dir.is_some() => settings.hidden.insert(game.appid),
                    false => false,
                };
            }
        });
        self.load_covers(covers, cx);
        count
    }

    /// 画像の変換は時間がかかるので、裏で進めて、後から反映する。
    fn load_covers(&self, covers: Vec<(i64, PathBuf)>, cx: &mut Context<Self>) {
        let covers_dir = self.store.covers_dir().to_owned();
        cx.spawn(async move |this, cx| {
            // 本数が多いと時間がかかるので、できた分から順に見せる。
            for chunk in covers.chunks(COVERS_AT_ONCE) {
                let tasks: Vec<_> = chunk
                    .iter()
                    .cloned()
                    .map(|(id, cover)| {
                        let covers_dir = covers_dir.clone();
                        let copy = async move { (id, store::copy_cover(&covers_dir, id, &cover)) };
                        cx.background_executor().spawn(copy)
                    })
                    .collect();
                let mut copies = Vec::new();
                for task in tasks {
                    copies.push(task.await);
                }
                let updated = this.update(cx, |library, cx| {
                    library.edit(cx, |store| {
                        copies
                            .iter()
                            // 壊れた画像があっても、ほかのゲームの画像は取り込む。
                            .filter_map(|(id, copy)| Some((*id, copy.as_ref().ok()?)))
                            .try_for_each(|(id, copy)| store.replace_cover(id, copy))
                    });
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 未インストールで取り込んだSteamゲームが入ったら、記録できるようにフォルダを覚える。
    pub fn find_new_installs(&self, cx: &mut Context<Self>) {
        let waiting: Vec<(i64, u32, Option<PathBuf>)> = self
            .games
            .iter()
            .filter_map(|game| Some((game.id, game.steam_appid?, game.install_dir.clone())))
            .collect();
        if waiting.is_empty() {
            return;
        }
        let found = cx.background_executor().spawn(async move {
            let mut waiting = waiting;
            waiting.retain(|(_, _, dir)| dir.as_ref().is_none_or(|dir| !dir.is_dir()));
            if waiting.is_empty() {
                return Vec::new();
            }
            // Steamが消えていても、この確認のためだけにエラーは出さない。
            let mut dirs = steam::install_dirs().unwrap_or_default();
            waiting
                .into_iter()
                .filter_map(|(id, appid, old)| Some((id, dirs.remove(&appid)?, old)))
                .filter(|(_, dir, old)| old.as_ref() != Some(dir))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            if found.is_empty() {
                return;
            }
            this.update(cx, |library, cx| {
                library.edit(cx, |store| {
                    found
                        .iter()
                        .try_for_each(|(id, dir, _)| store.set_install_dir(*id, dir))
                });
            })
            .ok();
        })
        .detach();
    }

    fn track(&mut self, processes: &[Process], cx: &mut Context<Self>) {
        let running = tracker::running_games(&self.games, processes);
        let was_active = self.games.iter().any(|game| self.is_running(game.id));
        if running.is_empty() && !was_active {
            return;
        }
        let events = match self.tracker.tick(&self.store, &running, now()) {
            Ok(events) => {
                self.tracking_failed = false;
                events
            }
            Err(error) => {
                if !std::mem::replace(&mut self.tracking_failed, true) {
                    cx.emit(LibraryEvent::Error(format!(
                        "プレイ時間を記録できませんでした: {error:#}"
                    )));
                }
                return;
            }
        };
        let first_plays: Vec<i64> = self
            .games
            .iter()
            .filter(|game| game.status == Status::Backlog)
            .filter(|game| events.contains(&Event::Started(game.id)))
            .map(|game| game.id)
            .collect();
        self.edit(cx, |store| {
            first_plays
                .iter()
                .try_for_each(|&id| store.set_status(id, Status::Playing))
        });
        // 対戦の結果は、ゲームを閉じた後なら揃っている。
        let riot_ended = events.iter().any(|event| match event {
            Event::Ended { game_id, .. } => self.game(*game_id).is_some_and(|g| g.riot.is_some()),
            Event::Started(_) => false,
        });
        if riot_ended {
            self.import_from_riot(false, cx);
        }
        for event in events {
            let title = |id| self.game(id).map(|game| game.title.clone());
            match event {
                Event::Started(id) => {
                    if let Some(title) = title(id) {
                        cx.emit(LibraryEvent::SessionStarted { title });
                    }
                }
                Event::Ended { game_id, seconds } => {
                    if let Some(title) = title(game_id) {
                        cx.emit(LibraryEvent::SessionEnded { title, seconds });
                    }
                }
            }
        }
    }
}

fn sync_achievements(store: &Store, record: &Record) -> Result<()> {
    let mut found = record.achievements.iter();
    found.try_for_each(|(&appid, &counts)| store.sync_achievements(appid, counts))
}

#[cfg(test)]
impl Library {
    /// テストの準備のために、記録を直接書き込む。
    pub fn prepare(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&Store) -> Result<()>) {
        self.edit(cx, change).unwrap();
    }
}
