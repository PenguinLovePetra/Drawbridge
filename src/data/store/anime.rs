//! アニメと、見た記録。

use std::path::{Path, PathBuf};

use anyhow::Result;
use rusqlite::{Row, params};

use super::Store;
use crate::domain::{Anime, FoundAnime, Stars, Viewing, WatchStatus, now, viewing_seconds};

impl Store {
    pub fn anime(&self) -> Result<Vec<Anime>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, anilist_id, title, cover_path, status, watched, episodes, rating,
                    season, studio, added_at,
                    (SELECT MAX(watched_at) FROM anime_views WHERE anime_id = anime.id)
             FROM anime",
        )?;
        let anime = statement
            .query_map([], read_anime)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(anime)
    }

    /// もう加えてあれば `None`。
    pub fn add_anime(&self, found: &FoundAnime) -> Result<Option<i64>> {
        let added = self.conn.execute(
            "INSERT INTO anime
                (anilist_id, title, status, episodes, minutes, season, studio, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (anilist_id) DO NOTHING",
            params![
                found.anilist_id,
                found.title,
                WatchStatus::Planned.key(),
                found.episodes,
                found.minutes,
                found.season,
                found.studio,
                now()
            ],
        )?;
        Ok((added > 0).then(|| self.conn.last_insert_rowid()))
    }

    /// 見た話数を変える。1話だけ進めたときは、いま見たものとして記録に残す。
    /// まとめて進めたときは、前に見たものを入れていると考えて、日付を付けない。
    pub fn set_watched(&self, anime: &Anime, watched: u32, at: i64) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        transaction.execute(
            "UPDATE anime SET watched = ?2, status = ?3 WHERE id = ?1",
            params![anime.id, watched, anime.status_after(watched).key()],
        )?;
        transaction.execute(
            "DELETE FROM anime_views WHERE anime_id = ?1 AND episode > ?2",
            params![anime.id, watched],
        )?;
        if watched == anime.watched + 1 {
            transaction.execute(
                "INSERT INTO anime_views (anime_id, episode, watched_at) VALUES (?1, ?2, ?3)",
                params![anime.id, watched, at],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// 配信サービスの視聴履歴を加える。同じ話の記録があれば、早いほうを残す。
    /// 増えた話の数を返す。
    pub fn import_viewings(&self, anime: &Anime, viewings: &[Viewing]) -> Result<usize> {
        let transaction = self.conn.unchecked_transaction()?;
        let count = || -> Result<i64> {
            let mut count = transaction
                .prepare_cached("SELECT COUNT(*) FROM anime_views WHERE anime_id = ?1")?;
            Ok(count.query_row([anime.id], |row| row.get(0))?)
        };
        let before = count()?;
        for viewing in viewings {
            transaction.execute(
                "INSERT INTO anime_views (anime_id, episode, watched_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET watched_at = MIN(watched_at, excluded.watched_at)",
                params![anime.id, viewing.episode, viewing.watched_at],
            )?;
        }
        let last = viewings.iter().map(|viewing| viewing.episode).max();
        if let Some(last) = last.filter(|&last| last > anime.watched) {
            transaction.execute(
                "UPDATE anime SET watched = ?2, status = ?3 WHERE id = ?1",
                params![anime.id, last, anime.status_after(last).key()],
            )?;
        }
        let added = count()? - before;
        transaction.commit()?;
        Ok(usize::try_from(added)?)
    }

    pub fn set_watch_status(&self, id: i64, status: WatchStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE anime SET status = ?2 WHERE id = ?1",
            params![id, status.key()],
        )?;
        Ok(())
    }

    pub fn rate_anime(&self, id: i64, rating: Stars) -> Result<()> {
        self.conn.execute(
            "UPDATE anime SET rating = ?2 WHERE id = ?1",
            params![id, rating.halves()],
        )?;
        Ok(())
    }

    /// 見た記録とメモも一緒に消える。
    pub fn delete_anime(&self, id: i64) -> Result<()> {
        let cover: Option<String> = self.conn.query_row(
            "DELETE FROM anime WHERE id = ?1 RETURNING cover_path",
            [id],
            |row| row.get(0),
        )?;
        self.remove_cover_file(cover.map(PathBuf::from));
        Ok(())
    }

    pub fn set_anime_cover(&self, id: i64, cover: &Path) -> Result<()> {
        self.conn.execute(
            "UPDATE anime SET cover_path = ?2 WHERE id = ?1",
            params![id, cover.to_string_lossy()],
        )?;
        Ok(())
    }

    /// 新しい順。
    pub fn viewings(&self, id: i64) -> Result<Vec<Viewing>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT episode, watched_at FROM anime_views WHERE anime_id = ?1
             ORDER BY watched_at DESC, episode DESC",
        )?;
        let viewings = statement
            .query_map([id], |row| {
                Ok(Viewing {
                    episode: row.get(0)?,
                    watched_at: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(viewings)
    }

    /// すべてのアニメの、見た時刻と、かかった秒数。
    pub fn all_viewings(&self) -> Result<Vec<(i64, i64, i64)>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT anime_id, watched_at, minutes
             FROM anime_views JOIN anime ON anime.id = anime_id",
        )?;
        let viewings = statement
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, viewing_seconds(row.get(2)?)))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(viewings)
    }
}

fn read_anime(row: &Row) -> rusqlite::Result<Anime> {
    Ok(Anime {
        id: row.get(0)?,
        anilist_id: row.get(1)?,
        title: row.get(2)?,
        cover_path: row.get::<_, Option<String>>(3)?.map(PathBuf::from),
        status: WatchStatus::from_key(&row.get::<_, String>(4)?),
        watched: row.get(5)?,
        episodes: row.get(6)?,
        rating: Stars::from_halves(row.get(7)?),
        season: row.get(8)?,
        studio: row.get(9)?,
        added_at: row.get(10)?,
        last_watched: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::TestStore;
    use super::*;
    use crate::domain::Subject;

    fn found(anilist_id: u32, episodes: Option<u32>) -> FoundAnime {
        FoundAnime {
            anilist_id,
            title: "アニメ".into(),
            thumbnail_url: String::new(),
            cover_url: String::new(),
            format: "TV",
            episodes,
            minutes: Some(24),
            season: "2026年秋".into(),
            studio: String::new(),
        }
    }

    #[test]
    fn imported_viewings_keep_the_earlier_date() {
        let store = TestStore::new();
        store.add_anime(&found(1, Some(3))).unwrap();
        let get = || store.anime().unwrap().remove(0);
        store.set_watched(&get(), 1, 500).unwrap();
        let viewing = |episode, watched_at| Viewing {
            episode,
            watched_at,
        };
        let history = [viewing(1, 100), viewing(2, 200)];
        assert_eq!(store.import_viewings(&get(), &history).unwrap(), 1);
        assert_eq!((get().watched, get().status), (2, WatchStatus::Watching));
        // もう一度取り込んでも、新しい日付のものが混ざっても、変わらない。
        let again = [viewing(1, 900), viewing(2, 200)];
        assert_eq!(store.import_viewings(&get(), &again).unwrap(), 0);
        let id = get().id;
        assert_eq!(
            store.viewings(id).unwrap(),
            [viewing(2, 200), viewing(1, 100)]
        );
        store.import_viewings(&get(), &[viewing(3, 300)]).unwrap();
        assert_eq!(get().status, WatchStatus::Finished);
    }

    #[test]
    fn episodes_are_recorded_one_by_one() {
        let store = TestStore::new();
        let id = store.add_anime(&found(1, Some(3))).unwrap().unwrap();
        assert_eq!(store.add_anime(&found(1, Some(3))).unwrap(), None);
        let watch = |watched, at| {
            let anime = store.anime().unwrap().remove(0);
            store.set_watched(&anime, watched, at).unwrap();
            let anime = store.anime().unwrap().remove(0);
            (anime.watched, anime.status, anime.last_watched)
        };
        assert_eq!(watch(1, 100), (1, WatchStatus::Watching, Some(100)));
        assert_eq!(watch(2, 200), (2, WatchStatus::Watching, Some(200)));
        assert_eq!(watch(3, 300), (3, WatchStatus::Finished, Some(300)));
        let episodes = |id| {
            let viewings = store.viewings(id).unwrap().into_iter();
            viewings.map(|viewing| viewing.episode).collect::<Vec<_>>()
        };
        assert_eq!(episodes(id), [3, 2, 1]);
        assert_eq!(store.all_viewings().unwrap()[0], (id, 100, 24 * 60));
        assert_eq!(watch(1, 400), (1, WatchStatus::Watching, Some(100)));
        assert_eq!(watch(3, 500), (3, WatchStatus::Finished, Some(100)));
        assert_eq!(episodes(id), [1], "まとめて進めた分には、日付を付けない");

        store.add_memo(Subject::Anime(id), 1, "よかった").unwrap();
        assert_eq!(store.memos(Subject::Anime(id)).unwrap()[0].text, "よかった");
        assert!(store.memos(Subject::Game(id)).unwrap().is_empty());
        store.delete_anime(id).unwrap();
        assert!(store.anime().unwrap().is_empty() && episodes(id).is_empty());
    }
}
