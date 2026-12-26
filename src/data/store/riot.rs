//! Riot Gamesの対戦の記録。

use std::path::Path;

use anyhow::Result;
use rusqlite::{OptionalExtension as _, params};

use super::Store;
use crate::domain::{RiotMatch, RiotTitle, Status, now};

impl Store {
    /// そのゲームのid。手で加えてあったものは、それを使う。
    pub fn riot_game(&self, title: RiotTitle, install_dir: Option<&Path>) -> Result<i64> {
        let dir = install_dir.map(|dir| dir.to_string_lossy().into_owned());
        let known: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM games
                 WHERE riot = ?1 OR (riot IS NULL AND steam_appid IS NULL
                                     AND (title = ?2 COLLATE NOCASE OR install_dir = ?3))
                 ORDER BY riot IS NULL, id LIMIT 1",
                params![title.key(), title.name(), dir],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = known {
            self.conn.execute(
                "UPDATE games SET riot = ?2, install_dir = COALESCE(?3, install_dir) WHERE id = ?1",
                params![id, title.key(), dir],
            )?;
            return Ok(id);
        }
        self.conn.execute(
            "INSERT INTO games (title, install_dir, status, riot, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![title.name(), dir, Status::Playing.key(), title.key(), now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn has_riot_game(&self, title: RiotTitle) -> Result<bool> {
        let mut found = self.conn.prepare("SELECT 1 FROM games WHERE riot = ?1")?;
        Ok(found.exists([title.key()])?)
    }

    /// まだ知らない対戦だけを残す。
    pub fn unknown_matches(&self, ids: Vec<String>) -> Result<Vec<String>> {
        let mut known = self
            .conn
            .prepare_cached("SELECT 1 FROM riot_matches WHERE id = ?1")?;
        let mut unknown = Vec::new();
        for id in ids {
            if !known.exists([&id])? {
                unknown.push(id);
            }
        }
        Ok(unknown)
    }

    /// 対戦を、プレイ履歴に加える。記録が残っていない対戦も、もう調べたことを覚えておく。
    ///
    /// Drawbridgeが同じ時間を記録していたら、時間は足さずに、結果だけを書き添える。
    pub fn add_match(&self, game_id: i64, id: &str, found: Option<&RiotMatch>) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        let new = transaction.execute(
            "INSERT INTO riot_matches (id, game_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
            params![id, game_id],
        )?;
        if let Some(found) = found.filter(|_| new > 0) {
            let (start, end) = (found.started_at, found.started_at + found.seconds);
            let recorded: Option<i64> = transaction
                .query_row(
                    "SELECT id FROM sessions
                     WHERE game_id = ?1 AND started_at < ?3 AND ended_at > ?2
                     ORDER BY started_at LIMIT 1",
                    params![game_id, start, end],
                    |row| row.get(0),
                )
                .optional()?;
            match recorded {
                Some(session) => transaction.execute(
                    "UPDATE sessions
                     SET memo = CASE memo WHEN '' THEN ?2 ELSE memo || '、' || ?2 END
                     WHERE id = ?1",
                    params![session, found.result],
                )?,
                None => transaction.execute(
                    "INSERT INTO sessions (game_id, started_at, ended_at, seconds, manual, memo)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                    params![game_id, start, end, found.seconds, found.result],
                )?,
            };
        }
        transaction.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{TestStore, input, played};
    use super::*;

    fn found(id: &str, started_at: i64, result: &str) -> RiotMatch {
        RiotMatch {
            id: id.into(),
            started_at,
            seconds: 1800,
            result: result.into(),
            champions: Vec::new(),
        }
    }

    #[test]
    fn matches_are_added_once_and_do_not_come_back() {
        let store = TestStore::new();
        let id = store.riot_game(RiotTitle::League, None).unwrap();
        assert_eq!(store.riot_game(RiotTitle::League, None).unwrap(), id);
        let one = found("JP1_1", 10_000, "勝利");
        for _ in 0..2 {
            store.add_match(id, "JP1_1", Some(&one)).unwrap();
        }
        store.add_match(id, "JP1_2", None).unwrap();
        let sessions = store.sessions(id).unwrap();
        assert_eq!((sessions.len(), &*sessions[0].memo), (1, "勝利"));
        assert_eq!(store.games().unwrap()[0].total_seconds, 1800);

        let ids = ["JP1_1", "JP1_2", "JP1_3"].map(String::from).to_vec();
        assert_eq!(store.unknown_matches(ids).unwrap(), ["JP1_3"]);
        store.delete_session(sessions[0].id).unwrap();
        store.add_match(id, "JP1_1", Some(&one)).unwrap();
        assert!(
            store.sessions(id).unwrap().is_empty(),
            "消した記録は戻らない"
        );
    }

    #[test]
    fn a_game_added_by_hand_is_used_and_time_is_not_counted_twice() {
        let store = TestStore::new();
        let own = store.add_game(&input("league of legends")).unwrap();
        let dir = Path::new("C:/Riot Games/League of Legends");
        assert_eq!(store.riot_game(RiotTitle::League, Some(dir)).unwrap(), own);
        assert_ne!(store.riot_game(RiotTitle::Tft, None).unwrap(), own);
        let game = store.games().unwrap().remove(0);
        assert_eq!(game.riot, Some(RiotTitle::League));
        assert_eq!(game.install_dir.as_deref(), Some(dir));

        store
            .add_manual_session(own, &played(9_000, 7_200, ""))
            .unwrap();
        for (id, start, result) in [("a", 9_600, "勝利"), ("b", 12_600, "敗北")] {
            let found = found(id, start, result);
            store.add_match(own, id, Some(&found)).unwrap();
        }
        let sessions = store.sessions(own).unwrap();
        assert_eq!((sessions.len(), &*sessions[0].memo), (1, "勝利、敗北"));
        assert_eq!(store.games().unwrap()[0].total_seconds, 7_200);
    }
}
