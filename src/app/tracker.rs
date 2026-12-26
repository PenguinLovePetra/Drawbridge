//! 動いているプロセスからプレイ中のゲームを見つけ、時間を記録する。

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use anyhow::Result;

use crate::data::processes::{Process, normalize};
use crate::data::store::Store;
use crate::domain::{Game, MIN_SESSION};

pub const POLL_INTERVAL: Duration = Duration::from_secs(5);
/// 1回の確認で加算する上限。PCがスリープしていた時間をプレイ時間に含めないため。
const MAX_STEP: i64 = 30;
/// ランチャーから本体へ切り替わる間など、これより短い途切れは同じ記録として扱う。
const GRACE: i64 = 30;
/// Drawbridgeを再起動したとき、直前の記録を引き継ぐ範囲。
const RESUME_WITHIN: i64 = 120;

pub fn running_games(games: &[Game], processes: &[Process]) -> HashSet<i64> {
    games
        .iter()
        .filter(|game| {
            let exe = game.exe_path.as_deref().map(normalize);
            let exe_name = game
                .exe_path
                .as_deref()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().to_lowercase());
            // ドライブ直下は無関係なアプリまで拾うので対象にしない。
            let dir = game
                .install_dir
                .as_deref()
                .map(normalize)
                .filter(|dir| dir.contains('\\'))
                .map(|dir| dir + "\\");
            processes.iter().any(|process| match &process.exe {
                Some(path) => {
                    exe.as_ref() == Some(path)
                        || dir.as_ref().is_some_and(|dir| path.starts_with(dir))
                }
                // 保護されたプロセスはパスを読めないので、ファイル名だけで判断する。
                None => exe_name.as_ref() == Some(&process.name),
            })
        })
        .map(|game| game.id)
        .collect()
}

struct Active {
    session_id: i64,
    last_seen: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Started(i64),
    Ended { game_id: i64, seconds: i64 },
}

#[derive(Default)]
pub struct Tracker {
    active: HashMap<i64, Active>,
}

impl Tracker {
    pub fn new(store: &Store, now: i64) -> Result<Tracker> {
        store.discard_short_sessions(MIN_SESSION, now - RESUME_WITHIN)?;
        Ok(Tracker::default())
    }

    pub fn is_active(&self, game_id: i64) -> bool {
        self.active.contains_key(&game_id)
    }

    pub fn active_session(&self, game_id: i64) -> Option<i64> {
        self.active.get(&game_id).map(|active| active.session_id)
    }

    pub fn forget(&mut self, game_id: i64) {
        self.active.remove(&game_id);
    }

    /// 毎回DBへ書くので、DrawbridgeやPCが突然落ちても失うのは直近の数秒だけ。
    pub fn tick(&mut self, store: &Store, running: &HashSet<i64>, now: i64) -> Result<Vec<Event>> {
        let mut events = Vec::new();
        for &game_id in running {
            if let Some(active) = self.active.get_mut(&game_id) {
                let step = (now - active.last_seen).clamp(0, MAX_STEP);
                if store.extend_session(active.session_id, now, step)? {
                    active.last_seen = now;
                    continue;
                }
                // 記録中の履歴が削除されたので、新しい記録として始め直す。
            }
            let session_id = store.start_session(game_id, now, now - RESUME_WITHIN)?;
            let active = Active {
                session_id,
                last_seen: now,
            };
            if self.active.insert(game_id, active).is_none() {
                events.push(Event::Started(game_id));
            }
        }

        let ended: Vec<i64> = self
            .active
            .iter()
            .filter(|(id, active)| !running.contains(id) && now - active.last_seen > GRACE)
            .map(|(&id, _)| id)
            .collect();
        for game_id in ended {
            let Some(active) = self.active.remove(&game_id) else {
                continue;
            };
            let seconds = store.session_seconds(active.session_id)?.unwrap_or(0);
            if seconds < MIN_SESSION {
                store.delete_session(active.session_id)?;
            }
            events.push(Event::Ended { game_id, seconds });
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::processes::list_processes;
    use crate::data::store::tests::{TestStore, input};
    use crate::domain::GameInput;

    fn process(exe: Option<&str>, name: &str) -> Process {
        Process {
            exe: exe.map(|exe| normalize(Path::new(exe))),
            name: name.into(),
        }
    }

    #[test]
    fn matches_by_exe_folder_and_protected_name() {
        let store = TestStore::new();
        let add = |exe: Option<&str>, dir: Option<&str>| {
            store
                .add_game(&GameInput {
                    exe_path: exe.map(Into::into),
                    install_dir: dir.map(Into::into),
                    ..input("game")
                })
                .unwrap()
        };
        let by_exe = add(Some("C:/Games/One/One.exe"), None);
        let by_dir = add(None, Some(r"D:\Steam\common\Two\"));
        let drive_root = add(None, Some(r"C:\"));
        let games = store.games().unwrap();
        let run = |processes: &[Process]| running_games(&games, processes);

        let one = run(&[process(Some(r"c:\games\one\ONE.EXE"), "one.exe")]);
        assert_eq!(one, HashSet::from([by_exe]));
        assert!(!one.contains(&drive_root));
        let two = run(&[process(Some(r"d:\steam\common\two\bin\x.exe"), "x.exe")]);
        assert_eq!(two, HashSet::from([by_dir]));
        assert!(run(&[process(Some(r"d:\steam\common\two 2\x.exe"), "x.exe")]).is_empty());
        assert!(run(&[process(Some(r"e:\other\one.exe"), "one.exe")]).is_empty());
        assert_eq!(run(&[process(None, "one.exe")]), HashSet::from([by_exe]));
    }

    #[test]
    fn records_time_across_short_gaps_but_not_sleep() {
        let store = TestStore::new();
        let id = store.add_game(&input("A")).unwrap();
        let mut tracker = Tracker::new(&store, 0).unwrap();
        let on = HashSet::from([id]);
        let off = HashSet::new();

        assert_eq!(
            tracker.tick(&store, &on, 1000).unwrap(),
            [Event::Started(id)]
        );
        for now in (1005..=1100).step_by(5) {
            assert!(tracker.tick(&store, &on, now).unwrap().is_empty());
        }
        // 20秒の途切れは同じ記録のまま続く。
        assert!(tracker.tick(&store, &off, 1110).unwrap().is_empty());
        assert!(tracker.tick(&store, &on, 1120).unwrap().is_empty());
        // 8時間のスリープは最大30秒しか加算しない。
        tracker.tick(&store, &on, 1120 + 8 * 3600).unwrap();

        let end = 1120 + 8 * 3600 + 31;
        assert_eq!(
            tracker.tick(&store, &off, end).unwrap(),
            [Event::Ended {
                game_id: id,
                seconds: 150
            }]
        );
        assert_eq!(store.sessions(id).unwrap().len(), 1);
        assert!(!tracker.is_active(id));
    }

    #[test]
    fn drops_sessions_shorter_than_a_minute() {
        let store = TestStore::new();
        let id = store.add_game(&input("A")).unwrap();
        let mut tracker = Tracker::new(&store, 0).unwrap();
        tracker.tick(&store, &HashSet::from([id]), 1000).unwrap();
        tracker.tick(&store, &HashSet::from([id]), 1010).unwrap();
        tracker.tick(&store, &HashSet::new(), 1050).unwrap();
        assert!(store.sessions(id).unwrap().is_empty());
    }

    #[test]
    fn resumes_after_restart_and_restarts_after_deletion() {
        let store = TestStore::new();
        let id = store.add_game(&input("A")).unwrap();
        let on = HashSet::from([id]);
        let mut tracker = Tracker::new(&store, 0).unwrap();
        tracker.tick(&store, &on, 1000).unwrap();
        tracker.tick(&store, &on, 1030).unwrap();

        let mut tracker = Tracker::new(&store, 1060).unwrap();
        tracker.tick(&store, &on, 1060).unwrap();
        tracker.tick(&store, &on, 1090).unwrap();
        let sessions = store.sessions(id).unwrap();
        assert_eq!((sessions.len(), sessions[0].seconds), (1, 60));

        store.delete_session(sessions[0].id).unwrap();
        assert!(tracker.tick(&store, &on, 1095).unwrap().is_empty());
        tracker.tick(&store, &on, 1100).unwrap();
        assert_eq!(store.sessions(id).unwrap()[0].seconds, 5);
    }

    #[test]
    fn finds_this_very_process() {
        let exe = normalize(&std::env::current_exe().unwrap());
        let processes = list_processes(&mut sysinfo::System::new().unwrap());
        assert!(processes.iter().any(|p| p.exe.as_ref() == Some(&exe)));
    }
}
