//! SQLiteへの保存。

mod anime;
mod board;
mod riot;

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::domain::{
    Achievements, Game, GameInput, MIN_SESSION, Memo, Play, RiotTitle, Session, SessionInput,
    Stars, Status, SteamGame, Subject, now,
};

/// `user_version` が n のDBには n 番目以降だけを適用する。公開後は既存の要素を書き換えず追記する。
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE games (
        id           INTEGER PRIMARY KEY,
        title        TEXT NOT NULL,
        exe_path     TEXT,
        install_dir  TEXT,
        launch_args  TEXT NOT NULL DEFAULT '',
        steam_appid  INTEGER UNIQUE,
        cover_path   TEXT,
        status       TEXT NOT NULL DEFAULT 'backlog',
        progress     INTEGER NOT NULL DEFAULT 0,
        rating       INTEGER NOT NULL DEFAULT 0,
        base_seconds INTEGER NOT NULL DEFAULT 0,
        base_last_played INTEGER,
        added_at     INTEGER NOT NULL
    );
    CREATE TABLE sessions (
        id         INTEGER PRIMARY KEY,
        game_id    INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        started_at INTEGER NOT NULL,
        ended_at   INTEGER NOT NULL,
        seconds    INTEGER NOT NULL,
        manual     INTEGER NOT NULL,
        memo       TEXT NOT NULL DEFAULT ''
    );
    CREATE INDEX sessions_by_game ON sessions(game_id, started_at);
    CREATE TABLE progress_logs (
        id         INTEGER PRIMARY KEY,
        game_id    INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        progress   INTEGER NOT NULL,
        text       TEXT NOT NULL
    );
    CREATE INDEX progress_logs_by_game ON progress_logs(game_id, created_at);
",
    "
    CREATE TABLE settings (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
",
    // steam_log_until: この時刻までに始まったプレイは、もうSteamの記録から取り込まない。
    "
    ALTER TABLE sessions ADD COLUMN from_steam INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE games ADD COLUMN steam_log_until INTEGER NOT NULL DEFAULT 0;
",
    "
    ALTER TABLE games ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
",
    // 評価を、星の数から、星半分の数に変える。
    "
    UPDATE games SET rating = rating * 2;
",
    // 進捗率 (games.progress と progress_logs.progress) は、この版から使わない。値は残しておく。
    "
    ALTER TABLE games ADD COLUMN achievements INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE games ADD COLUMN achievements_total INTEGER NOT NULL DEFAULT 0;
",
    // riot_matches: もう取り込んだ対戦。履歴から消しても、また取り込まないように残しておく。
    "
    ALTER TABLE games ADD COLUMN riot TEXT;
    CREATE UNIQUE INDEX games_by_riot ON games(riot);
    CREATE TABLE riot_matches (
        id      TEXT PRIMARY KEY,
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE
    );
",
    // anime_views: 1話ずつ見た記録。まとめて「見た」にした話数は、日付が分からないので入れない。
    "
    CREATE TABLE anime (
        id         INTEGER PRIMARY KEY,
        anilist_id INTEGER NOT NULL UNIQUE,
        title      TEXT NOT NULL,
        cover_path TEXT,
        status     TEXT NOT NULL,
        watched    INTEGER NOT NULL DEFAULT 0,
        episodes   INTEGER,
        minutes    INTEGER,
        rating     INTEGER NOT NULL DEFAULT 0,
        season     TEXT NOT NULL,
        studio     TEXT NOT NULL,
        added_at   INTEGER NOT NULL
    );
    CREATE TABLE anime_views (
        anime_id   INTEGER NOT NULL REFERENCES anime(id) ON DELETE CASCADE,
        episode    INTEGER NOT NULL,
        watched_at INTEGER NOT NULL,
        PRIMARY KEY (anime_id, episode)
    );
    CREATE TABLE anime_memos (
        id         INTEGER PRIMARY KEY,
        anime_id   INTEGER NOT NULL REFERENCES anime(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        text       TEXT NOT NULL
    );
    CREATE INDEX anime_memos_by_anime ON anime_memos(anime_id, created_at);
",
    // board_items.picture: 「board」フォルダの中のファイル名。stack が大きいほど手前にある。
    "
    CREATE TABLE board_items (
        id      INTEGER PRIMARY KEY,
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        x       REAL NOT NULL,
        y       REAL NOT NULL,
        stack   INTEGER NOT NULL,
        kind    TEXT NOT NULL,
        text    TEXT NOT NULL,
        url     TEXT,
        paper   TEXT,
        picture TEXT,
        ratio   REAL
    );
    CREATE INDEX board_items_by_game ON board_items(game_id, stack);
    CREATE TABLE board_yarns (
        from_id INTEGER NOT NULL REFERENCES board_items(id) ON DELETE CASCADE,
        to_id   INTEGER NOT NULL REFERENCES board_items(id) ON DELETE CASCADE,
        PRIMARY KEY (from_id, to_id)
    );
",
    // ボードを、アニメにも持たせる。どちらか一方だけが入る。
    "
    CREATE TABLE new_items (
        id       INTEGER PRIMARY KEY,
        game_id  INTEGER REFERENCES games(id) ON DELETE CASCADE,
        anime_id INTEGER REFERENCES anime(id) ON DELETE CASCADE,
        x        REAL NOT NULL,
        y        REAL NOT NULL,
        stack    INTEGER NOT NULL,
        kind     TEXT NOT NULL,
        text     TEXT NOT NULL,
        url      TEXT,
        paper    TEXT,
        picture  TEXT,
        ratio    REAL,
        CHECK ((game_id IS NULL) <> (anime_id IS NULL))
    );
    CREATE TABLE new_yarns (
        from_id INTEGER NOT NULL REFERENCES new_items(id) ON DELETE CASCADE,
        to_id   INTEGER NOT NULL REFERENCES new_items(id) ON DELETE CASCADE,
        PRIMARY KEY (from_id, to_id)
    );
    INSERT INTO new_items (id, game_id, x, y, stack, kind, text, url, paper, picture, ratio)
        SELECT id, game_id, x, y, stack, kind, text, url, paper, picture, ratio FROM board_items;
    INSERT INTO new_yarns SELECT from_id, to_id FROM board_yarns;
    DROP TABLE board_yarns;
    DROP TABLE board_items;
    ALTER TABLE new_items RENAME TO board_items;
    ALTER TABLE new_yarns RENAME TO board_yarns;
    CREATE INDEX board_items_by_game ON board_items(game_id, stack);
    CREATE INDEX board_items_by_anime ON board_items(anime_id, stack);
",
];

/// 名前を変える前の、データのフォルダの名前。
const OLD_NAME: &str = "BookLib";

pub struct Store {
    conn: Connection,
    covers_dir: PathBuf,
    /// ボードに貼った画像。
    pictures_dir: PathBuf,
    /// 二重起動すると同じプレイを二重に数えてしまうため、開いている間ロックし続ける。
    _lock: File,
}

impl Store {
    /// `DRAWBRIDGE_DATA_DIR` があればそこを、なければ `%LOCALAPPDATA%\Drawbridge` を使う。
    pub fn open_default() -> Result<Store> {
        if let Some(dir) = std::env::var_os("DRAWBRIDGE_DATA_DIR") {
            return Store::open(Path::new(&dir));
        }
        let local =
            std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA が設定されていません")?;
        let dir = Path::new(&local).join("Drawbridge");
        take_over(&Path::new(&local).join(OLD_NAME), &dir)?;
        Store::open(&dir)
    }

    pub fn open(dir: &Path) -> Result<Store> {
        let (covers_dir, pictures_dir) = (dir.join("covers"), dir.join("board"));
        for dir in [&covers_dir, &pictures_dir] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("{} を作成できません", dir.display()))?;
        }
        let lock = File::create(dir.join("lock"))?;
        ensure!(lock.try_lock().is_ok(), "Drawbridgeはすでに起動しています");
        let mut conn = Connection::open(dir.join("library.db"))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut conn)?;
        let store = Store {
            conn,
            covers_dir,
            pictures_dir,
            _lock: lock,
        };
        store.relink_covers()?;
        store.sweep_pictures()?;
        Ok(store)
    }

    /// カバーの場所は絶対パスで保存しているので、データのフォルダが別の場所へ移ったら書き直す。
    fn relink_covers(&self) -> Result<()> {
        for game in self.games()? {
            let Some(cover) = game.cover_path else {
                continue;
            };
            let Some(here) = cover.file_name().map(|name| self.covers_dir.join(name)) else {
                continue;
            };
            if here != cover && here.is_file() {
                self.conn.execute(
                    "UPDATE games SET cover_path = ?2 WHERE id = ?1",
                    params![game.id, here.to_string_lossy()],
                )?;
            }
        }
        Ok(())
    }

    pub fn games(&self) -> Result<Vec<Game>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT g.id, g.title, g.exe_path, g.install_dir, g.launch_args, g.steam_appid,
                    g.cover_path, g.status, g.rating, g.added_at,
                    g.base_seconds + COALESCE(SUM(s.seconds), 0),
                    NULLIF(MAX(COALESCE(MAX(s.ended_at), 0), COALESCE(g.base_last_played, 0)), 0),
                    g.position, g.achievements, g.achievements_total, g.riot
             FROM games g LEFT JOIN sessions s ON s.game_id = g.id
             GROUP BY g.id",
        )?;
        let games = statement
            .query_map([], read_game)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(games)
    }

    pub fn add_game(&self, input: &GameInput) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO games (title, exe_path, install_dir, launch_args, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                input.title,
                path_text(&input.exe_path),
                path_text(&input.install_dir),
                input.launch_args,
                now()
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_game(&self, id: i64, input: &GameInput) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET title = ?2, exe_path = ?3, install_dir = ?4, launch_args = ?5
             WHERE id = ?1",
            params![
                id,
                input.title,
                path_text(&input.exe_path),
                path_text(&input.install_dir),
                input.launch_args
            ],
        )?;
        Ok(())
    }

    /// 登録済みのゲームには何もしない。
    pub fn import_steam_game(&self, game: &SteamGame) -> Result<Option<i64>> {
        let status = match (game.played_seconds > 0, &game.install_dir) {
            (false, _) => Status::Backlog,
            (true, Some(_)) => Status::Playing,
            (true, None) => Status::Paused,
        };
        let inserted = self.conn.execute(
            "INSERT INTO games
                (title, install_dir, steam_appid, status, base_seconds, base_last_played, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (steam_appid) DO NOTHING",
            params![
                game.title,
                path_text(&game.install_dir),
                game.appid,
                status.key(),
                game.played_seconds,
                game.last_played,
                now()
            ],
        )?;
        Ok((inserted > 0).then(|| self.conn.last_insert_rowid()))
    }

    /// Drawbridgeを閉じていた間に遊んだ分を、Steamの記録で補う。変わったときだけ `true`。
    ///
    /// Steamの時間には自動で記録した分も含まれるので、それを引いた残りを取り込み分とする。
    /// Steam側の記録は遅れて増えるため、いまより短くはしない。
    pub fn sync_steam_time(
        &self,
        appid: u32,
        played_seconds: i64,
        last_played: Option<i64>,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "WITH steam AS (
                SELECT id,
                       MAX(base_seconds, ?2 - (SELECT COALESCE(SUM(seconds), 0) FROM sessions
                                               WHERE game_id = games.id AND manual = 0)) AS seconds,
                       NULLIF(MAX(COALESCE(base_last_played, 0), COALESCE(?3, 0)), 0) AS played
                FROM games WHERE steam_appid = ?1
             )
             UPDATE games SET base_seconds = steam.seconds, base_last_played = steam.played
             FROM steam
             WHERE games.id = steam.id
               AND (base_seconds <> steam.seconds OR base_last_played IS NOT steam.played)",
            params![appid, played_seconds, last_played],
        )?;
        Ok(changed > 0)
    }

    /// Steamの記録にあるプレイのうち、まだ知らないものを履歴に加え、その件数を返す。
    ///
    /// Drawbridgeや手動の記録と重なるものは加えない。合計時間にはもう含まれているはずなので、
    /// その分を取り込み分から移す。
    pub fn import_plays(&self, plays: &[Play]) -> Result<usize> {
        let transaction = self.conn.unchecked_transaction()?;
        let mut known =
            transaction.prepare("SELECT id, steam_log_until FROM games WHERE steam_appid = ?1")?;
        let mut insert = transaction.prepare(
            "INSERT INTO sessions (game_id, started_at, ended_at, seconds, manual, from_steam)
             SELECT ?1, ?2, ?3, ?3 - ?2, 0, 1
             WHERE NOT EXISTS (SELECT 1 FROM sessions
                               WHERE game_id = ?1 AND started_at < ?3 AND ended_at > ?2)",
        )?;
        let mut mark = transaction.prepare(
            "UPDATE games SET steam_log_until = MAX(steam_log_until, ?2),
                              base_seconds = MAX(base_seconds - ?3, 0)
             WHERE id = ?1",
        )?;
        let mut added = 0;
        for play in plays {
            let game = known
                .query_row([play.appid], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            let Some((id, until)) = game else {
                continue;
            };
            let (id, until): (i64, i64) = (id, until);
            if play.started_at <= until {
                continue;
            }
            let seconds = play.ended_at - play.started_at;
            let inserted = match seconds >= MIN_SESSION {
                true => insert.execute([id, play.started_at, play.ended_at])?,
                false => 0,
            };
            mark.execute([id, play.started_at, seconds * inserted as i64])?;
            added += inserted;
        }
        drop((known, insert, mark));
        transaction.commit()?;
        Ok(added)
    }

    pub fn set_install_dir(&self, id: i64, dir: &Path) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET install_dir = ?2 WHERE id = ?1",
            params![id, dir.to_string_lossy()],
        )?;
        Ok(())
    }

    pub fn settings(&self) -> Result<HashMap<String, String>> {
        let mut statement = self.conn.prepare("SELECT key, value FROM settings")?;
        let settings = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(settings)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// 履歴と進捗メモも一緒に消える。
    pub fn delete_game(&self, id: i64) -> Result<()> {
        let cover = self.cover_path(id)?;
        self.conn.execute("DELETE FROM games WHERE id = ?1", [id])?;
        self.remove_cover_file(cover);
        Ok(())
    }

    pub fn set_status(&self, id: i64, status: Status) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET status = ?2 WHERE id = ?1",
            params![id, status.key()],
        )?;
        Ok(())
    }

    /// Steamの実績の数を写す。すべて解除したところで、ステータスを「コンプリート」にする。
    /// その後で自分で変えたステータスは、そのままにする。
    pub fn sync_achievements(&self, appid: u32, found: Achievements) -> Result<()> {
        self.conn.execute(
            "UPDATE games
             SET achievements = ?2, achievements_total = ?3,
                 status = CASE WHEN ?2 >= ?3 THEN ?4 ELSE status END
             WHERE steam_appid = ?1 AND (achievements <> ?2 OR achievements_total <> ?3)",
            params![appid, found.unlocked, found.total, Status::Completed.key()],
        )?;
        Ok(())
    }

    pub fn set_rating(&self, id: i64, rating: Stars) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET rating = ?2 WHERE id = ?1",
            params![id, rating.halves()],
        )?;
        Ok(())
    }

    /// 自分で並べた順番を、まとめて保存する。
    pub fn set_positions(&self, positions: &[(i64, i64)]) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        let mut update = transaction.prepare("UPDATE games SET position = ?2 WHERE id = ?1")?;
        for &(id, position) in positions {
            update.execute([id, position])?;
        }
        drop(update);
        transaction.commit()?;
        Ok(())
    }

    /// データを置いているフォルダ。
    pub fn dir(&self) -> &Path {
        self.covers_dir.parent().unwrap_or(&self.covers_dir)
    }

    pub fn covers_dir(&self) -> &Path {
        &self.covers_dir
    }

    /// 前の画像ファイルは消える。
    pub fn replace_cover(&self, id: i64, cover: &Path) -> Result<()> {
        let old = self.cover_path(id)?;
        self.conn.execute(
            "UPDATE games SET cover_path = ?2 WHERE id = ?1",
            params![id, cover.to_string_lossy()],
        )?;
        self.remove_cover_file(old);
        Ok(())
    }

    fn cover_path(&self, id: i64) -> Result<Option<PathBuf>> {
        let path: Option<Option<String>> = self
            .conn
            .query_row("SELECT cover_path FROM games WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(path.flatten().map(PathBuf::from))
    }

    /// データフォルダの中の画像だけを消す。
    fn remove_cover_file(&self, path: Option<PathBuf>) {
        if let Some(path) = path
            && path.parent() == Some(self.covers_dir.as_path())
        {
            // 残っても害のない画像なので、消せなくても操作は成功とする。
            let _ = std::fs::remove_file(path);
        }
    }

    pub fn sessions(&self, game_id: i64) -> Result<Vec<Session>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, started_at, ended_at, seconds, manual, memo, from_steam FROM sessions
             WHERE game_id = ?1 ORDER BY started_at DESC, id DESC",
        )?;
        let sessions = statement
            .query_map([game_id], |row| {
                Ok(Session {
                    id: row.get(0)?,
                    started_at: row.get(1)?,
                    ended_at: row.get(2)?,
                    seconds: row.get(3)?,
                    manual: row.get(4)?,
                    memo: row.get(5)?,
                    from_steam: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sessions)
    }

    /// すべてのゲームのプレイ。ゲームのid、始めた時刻、遊んだ秒数。
    pub fn plays(&self) -> Result<Vec<(i64, i64, i64)>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT game_id, started_at, seconds FROM sessions")?;
        let plays = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(plays)
    }

    pub fn add_manual_session(&self, game_id: i64, input: &SessionInput) -> Result<()> {
        let SessionInput {
            started_at,
            seconds,
            memo,
        } = input;
        ensure!(*seconds > 0, "プレイ時間は1分以上にしてください");
        self.conn.execute(
            "INSERT INTO sessions (game_id, started_at, ended_at, seconds, manual, memo)
             VALUES (?1, ?2, ?3, ?4, 1, ?5)",
            params![game_id, started_at, started_at + seconds, seconds, memo],
        )?;
        Ok(())
    }

    /// 削除した記録を元に戻す。
    pub fn restore_session(&self, game_id: i64, session: &Session) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sessions
                (game_id, started_at, ended_at, seconds, manual, memo, from_steam)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                game_id,
                session.started_at,
                session.ended_at,
                session.seconds,
                session.manual,
                session.memo,
                session.from_steam
            ],
        )?;
        Ok(())
    }

    /// 消した記録が、Steamの記録からまた現れないようにする。
    pub fn delete_session(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET steam_log_until = MAX(steam_log_until, sessions.ended_at)
             FROM sessions WHERE sessions.id = ?1 AND games.id = sessions.game_id
                             AND sessions.manual = 0",
            [id],
        )?;
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", [id])?;
        Ok(())
    }

    /// 自動記録を始める。`resume_after` 以降まで続いていた記録があれば、その続きにする。
    pub fn start_session(&self, game_id: i64, now: i64, resume_after: i64) -> Result<i64> {
        let recent = self
            .conn
            .query_row(
                "SELECT id FROM sessions
                 WHERE game_id = ?1 AND manual = 0 AND ended_at >= ?2
                 ORDER BY ended_at DESC LIMIT 1",
                params![game_id, resume_after],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = recent {
            return Ok(id);
        }
        self.conn.execute(
            "INSERT INTO sessions (game_id, started_at, ended_at, seconds, manual)
             VALUES (?1, ?2, ?2, 0, 0)",
            params![game_id, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// 記録が削除されていた場合は `false`。
    pub fn extend_session(&self, id: i64, now: i64, seconds: i64) -> Result<bool> {
        let updated = self.conn.execute(
            "UPDATE sessions SET ended_at = ?2, seconds = seconds + ?3 WHERE id = ?1",
            params![id, now, seconds],
        )?;
        Ok(updated > 0)
    }

    pub fn session_seconds(&self, id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT seconds FROM sessions WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// 起動直後に終了したなど、短すぎる自動記録を片付ける。
    pub fn discard_short_sessions(&self, shorter_than: i64, ended_before: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM sessions WHERE manual = 0 AND seconds < ?1 AND ended_at < ?2",
            params![shorter_than, ended_before],
        )?;
        Ok(())
    }

    /// 新しい順。
    pub fn memos(&self, subject: Subject) -> Result<Vec<Memo>> {
        let (sql, id) = match subject {
            Subject::Game(id) => (
                "SELECT id, created_at, text FROM progress_logs WHERE game_id = ?1
                 ORDER BY created_at DESC, id DESC",
                id,
            ),
            Subject::Anime(id) => (
                "SELECT id, created_at, text FROM anime_memos WHERE anime_id = ?1
                 ORDER BY created_at DESC, id DESC",
                id,
            ),
        };
        let mut statement = self.conn.prepare_cached(sql)?;
        let memos = statement
            .query_map([id], |row| {
                Ok(Memo {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    text: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(memos)
    }

    pub fn add_memo(&self, subject: Subject, created_at: i64, text: &str) -> Result<()> {
        let (sql, id) = match subject {
            Subject::Game(id) => (
                "INSERT INTO progress_logs (game_id, created_at, progress, text)
                 VALUES (?1, ?2, 0, ?3)",
                id,
            ),
            Subject::Anime(id) => (
                "INSERT INTO anime_memos (anime_id, created_at, text) VALUES (?1, ?2, ?3)",
                id,
            ),
        };
        self.conn.execute(sql, params![id, created_at, text])?;
        Ok(())
    }

    /// `id` はメモのid。
    pub fn delete_memo(&self, subject: Subject, id: i64) -> Result<()> {
        let sql = match subject {
            Subject::Game(_) => "DELETE FROM progress_logs WHERE id = ?1",
            Subject::Anime(_) => "DELETE FROM anime_memos WHERE id = ?1",
        };
        self.conn.execute(sql, [id])?;
        Ok(())
    }
}

/// 画像を縮小してデータフォルダへコピーし、元の画像が消えても表示できるようにする。
/// 重い処理なので、画面のスレッドでは呼ばない。
pub fn copy_cover(covers_dir: &Path, game_id: i64, source: &Path) -> Result<PathBuf> {
    let bytes =
        std::fs::read(source).with_context(|| format!("{} を開けません", source.display()))?;
    save_cover(covers_dir, &game_id.to_string(), &bytes)
        .with_context(|| format!("{} をカバーにできません", source.display()))
}

/// `name` は、ファイル名の頭に付ける、何のカバーかを表す名前。
pub fn save_cover(covers_dir: &Path, name: &str, image: &[u8]) -> Result<PathBuf> {
    let image = image::load_from_memory(image).context("画像として読めません")?;
    // 描画側はパス単位で画像をキャッシュするため、差し替えのたびに別名にする。
    let stamp = chrono::Utc::now().timestamp_micros();
    let target = covers_dir.join(format!("{name}-{stamp}.jpg"));
    image.thumbnail(600, 900).into_rgb8().save(&target)?;
    Ok(target)
}

/// 名前を変える前のアプリが使っていたフォルダを、そのまま引き継ぐ。
fn take_over(old: &Path, new: &Path) -> Result<()> {
    if new.exists() || !old.join("library.db").is_file() {
        return Ok(());
    }
    std::fs::rename(old, new).with_context(|| {
        format!("{OLD_NAME}のデータを引き継げません。{OLD_NAME}が起動していれば閉じてから、もう一度開いてください")
    })
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let version = usize::try_from(version)?;
    ensure!(
        version <= MIGRATIONS.len(),
        "このデータは新しいバージョンのDrawbridgeで作られています"
    );
    for (ix, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = conn.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", (ix + 1) as i64)?;
        transaction.commit()?;
    }
    Ok(())
}

fn read_game(row: &Row) -> rusqlite::Result<Game> {
    let path = |ix| -> rusqlite::Result<Option<PathBuf>> {
        Ok(row.get::<_, Option<String>>(ix)?.map(PathBuf::from))
    };
    Ok(Game {
        id: row.get(0)?,
        title: row.get(1)?,
        exe_path: path(2)?,
        install_dir: path(3)?,
        launch_args: row.get(4)?,
        steam_appid: row.get(5)?,
        cover_path: path(6)?,
        status: Status::from_key(&row.get::<_, String>(7)?),
        rating: Stars::from_halves(row.get(8)?),
        added_at: row.get(9)?,
        total_seconds: row.get(10)?,
        last_played: row.get(11)?,
        position: row.get(12)?,
        achievements: Some(Achievements {
            unlocked: row.get(13)?,
            total: row.get(14)?,
        })
        .filter(|found| found.total > 0),
        riot: row
            .get::<_, Option<String>>(15)?
            .and_then(|key| RiotTitle::from_key(&key)),
    })
}

fn path_text(path: &Option<PathBuf>) -> Option<String> {
    path.as_ref()
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(test)]
pub mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// テストごとに別のフォルダを使い、終わったら消す。画面のテストではGPUIがDBを開いたまま
    /// 終わるので消しきれないが、`target` の中なので `cargo clean` で片付く。
    pub struct TestStore {
        pub store: Option<Store>,
        pub dir: PathBuf,
    }

    impl TestStore {
        pub fn new() -> TestStore {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-data");
            let dir = root.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            // プロセスの番号は使い回されるので、前に片付かなかったものが残っていることがある。
            let _ = std::fs::remove_dir_all(&dir);
            TestStore {
                store: Some(Store::open(&dir).unwrap()),
                dir,
            }
        }
    }

    impl std::ops::Deref for TestStore {
        type Target = Store;
        fn deref(&self) -> &Store {
            self.store.as_ref().unwrap()
        }
    }

    impl Drop for TestStore {
        fn drop(&mut self) {
            self.store.take();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    pub fn input(title: &str) -> GameInput {
        GameInput {
            title: title.into(),
            ..Default::default()
        }
    }

    /// 手で加えるプレイ。
    pub fn played(started_at: i64, seconds: i64, memo: &str) -> SessionInput {
        SessionInput {
            started_at,
            seconds,
            memo: memo.into(),
        }
    }

    #[test]
    fn data_of_the_old_app_is_taken_over_with_its_covers() {
        let old = TestStore::new();
        let new = old.dir.with_extension("renamed");
        let id = old.add_game(&input("A")).unwrap();
        let cover = old.covers_dir().join("1-1.jpg");
        std::fs::write(&cover, "").unwrap();
        old.replace_cover(id, &cover).unwrap();

        assert!(take_over(&old.dir, &new).is_err(), "起動中は動かさない");
        assert!(cover.is_file() && !new.exists());
        let dir = old.dir.clone();
        let mut old = old;
        old.store.take();
        take_over(&dir, &new).unwrap();
        assert!(!dir.exists());

        let store = Store::open(&new).unwrap();
        let game = store.games().unwrap().remove(0);
        assert_eq!(game.title, "A");
        assert_eq!(game.cover_path, Some(new.join("covers").join("1-1.jpg")));

        // 新しいデータがあるときは、古いフォルダに触らない。
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("library.db"), "").unwrap();
        take_over(&dir, &new).unwrap();
        assert!(dir.join("library.db").is_file());
        drop(store);
        std::fs::remove_dir_all(&new).unwrap();
    }

    #[test]
    fn totals_include_base_time_and_sessions() {
        let store = TestStore::new();
        let steam = SteamGame {
            appid: 10,
            title: "Steam Game".into(),
            install_dir: Some("C:/Games/A".into()),
            cover: None,
            played_seconds: 600,
            last_played: Some(50),
        };
        let id = store.import_steam_game(&steam).unwrap().unwrap();
        assert_eq!(store.games().unwrap()[0].last_played, Some(50));
        store
            .add_manual_session(id, &played(100, 120, "memo"))
            .unwrap();

        let game = &store.games().unwrap()[0];
        assert_eq!(game.total_seconds, 720);
        assert_eq!(game.last_played, Some(220));
        assert_eq!(game.status, Status::Playing);
        assert!(store.import_steam_game(&steam).unwrap().is_none());
        assert_eq!(store.games().unwrap().len(), 1);
    }

    #[test]
    fn steam_time_fills_only_what_was_not_recorded() {
        let store = TestStore::new();
        let mut steam = SteamGame {
            appid: 10,
            title: "A".into(),
            install_dir: None,
            cover: None,
            played_seconds: 3600,
            last_played: Some(100),
        };
        let id = store.import_steam_game(&steam).unwrap().unwrap();
        let session = store.start_session(id, 1000, 0).unwrap();
        store.extend_session(session, 1600, 600).unwrap();
        store.add_manual_session(id, &played(2000, 50, "")).unwrap();
        let sync = |steam: &SteamGame| {
            store.sync_steam_time(steam.appid, steam.played_seconds, steam.last_played)
        };
        let total = || store.games().unwrap()[0].total_seconds;
        assert_eq!(total(), 3600 + 600 + 50);

        // 記録した10分がSteamにも足されただけなら、何も変わらない。
        steam.played_seconds = 3600 + 600;
        assert!(!sync(&steam).unwrap());
        // さらに、記録していない20分を遊んでいた。
        steam.played_seconds += 1200;
        steam.last_played = Some(5000);
        assert!(sync(&steam).unwrap());
        assert_eq!(total(), 3600 + 600 + 1200 + 50);
        assert_eq!(store.games().unwrap()[0].last_played, Some(5000));
        assert!(!sync(&steam).unwrap());
        // Steamの記録が古いときに、減らさない。
        steam.played_seconds = 0;
        assert!(!sync(&steam).unwrap());
    }

    #[test]
    fn steam_plays_become_records_only_once() {
        let store = TestStore::new();
        let steam = SteamGame {
            appid: 10,
            title: "A".into(),
            install_dir: None,
            cover: None,
            played_seconds: 5000,
            last_played: None,
        };
        let id = store.import_steam_game(&steam).unwrap().unwrap();
        // Drawbridgeが自分で記録した分。
        let own = store.start_session(id, 10_000, 9_999).unwrap();
        store.extend_session(own, 10_600, 600).unwrap();
        let play = |appid, started_at, ended_at| Play {
            appid,
            started_at,
            ended_at,
        };
        let mut plays = vec![
            play(10, 1_000, 2_000),
            play(99, 1_000, 2_000),
            play(10, 3_000, 3_030),
            play(10, 9_990, 10_605),
        ];
        assert_eq!(store.import_plays(&plays).unwrap(), 1);
        assert_eq!(store.import_plays(&plays).unwrap(), 0);
        // 履歴に移しただけで、合計は変わらない。
        assert_eq!(store.games().unwrap()[0].total_seconds, 5600);
        let sessions = store.sessions(id).unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(
            (sessions[1].started_at, sessions[1].seconds),
            (1_000, 1_000)
        );
        assert!(sessions[1].from_steam && !sessions[0].from_steam);

        // 新しいプレイだけが加わる。消したものは、戻ってこない。
        plays.push(play(10, 20_000, 21_000));
        assert_eq!(store.import_plays(&plays).unwrap(), 1);
        for session in store.sessions(id).unwrap() {
            store.delete_session(session.id).unwrap();
        }
        assert_eq!(store.import_plays(&plays).unwrap(), 0);

        // Drawbridgeの記録を消したときも、同じプレイをSteamの記録から戻さない。
        let own = store.start_session(id, 30_000, 29_999).unwrap();
        store.extend_session(own, 30_600, 600).unwrap();
        store.delete_session(own).unwrap();
        plays.push(play(10, 29_995, 30_604));
        assert_eq!(store.import_plays(&plays).unwrap(), 0);
    }

    #[test]
    fn unlocking_everything_completes_the_game_once() {
        let store = TestStore::new();
        let steam = SteamGame {
            appid: 10,
            title: "A".into(),
            install_dir: None,
            cover: None,
            played_seconds: 60,
            last_played: None,
        };
        let id = store.import_steam_game(&steam).unwrap().unwrap();
        let sync = |unlocked, total| {
            let found = Achievements { unlocked, total };
            store.sync_achievements(10, found).unwrap();
            store.games().unwrap().remove(0)
        };
        assert_eq!(store.games().unwrap()[0].achievements, None);
        let game = sync(4, 5);
        assert_eq!(game.achievements.unwrap().unlocked, 4);
        assert_eq!(game.status, Status::Paused);
        assert_eq!(sync(5, 5).status, Status::Completed);
        store.set_status(id, Status::Playing).unwrap();
        assert_eq!(
            sync(5, 5).status,
            Status::Playing,
            "自分で変えたら、そのまま"
        );
        assert_eq!(sync(5, 8).status, Status::Playing, "DLCで増えることがある");
    }

    #[test]
    fn a_played_game_that_is_not_installed_is_paused() {
        let store = TestStore::new();
        let mut steam = SteamGame {
            appid: 10,
            title: "A".into(),
            install_dir: None,
            cover: None,
            played_seconds: 600,
            last_played: None,
        };
        let id = store.import_steam_game(&steam).unwrap().unwrap();
        steam.appid = 20;
        steam.played_seconds = 0;
        store.import_steam_game(&steam).unwrap();
        let games = store.games().unwrap();
        assert_eq!(games[0].status, Status::Paused);
        assert_eq!(games[0].install_dir, None);
        assert_eq!(games[1].status, Status::Backlog);

        store.set_install_dir(id, Path::new("C:/Games/A")).unwrap();
        assert_eq!(
            store.games().unwrap()[0].install_dir,
            Some("C:/Games/A".into())
        );
    }

    #[test]
    fn deleted_records_can_be_restored() {
        let store = TestStore::new();
        let id = store.add_game(&input("A")).unwrap();
        store
            .add_manual_session(id, &played(100, 120, "memo"))
            .unwrap();
        store.add_memo(Subject::Game(id), 50, "第1章").unwrap();
        let session = store.sessions(id).unwrap().remove(0);
        let memo = store.memos(Subject::Game(id)).unwrap().remove(0);
        store.delete_session(session.id).unwrap();
        store.delete_memo(Subject::Game(id), memo.id).unwrap();
        assert_eq!(store.games().unwrap()[0].total_seconds, 0);

        store.restore_session(id, &session).unwrap();
        store
            .add_memo(Subject::Game(id), memo.created_at, &memo.text)
            .unwrap();
        let restored = store.sessions(id).unwrap().remove(0);
        assert_eq!((restored.started_at, restored.ended_at), (100, 220));
        assert_eq!((restored.manual, restored.memo.as_str()), (true, "memo"));
        let restored = store.memos(Subject::Game(id)).unwrap().remove(0);
        assert_eq!((restored.created_at, &*restored.text), (50, "第1章"));
    }

    #[test]
    fn settings_are_saved_and_old_data_is_upgraded() {
        let mut test = TestStore::new();
        test.add_game(&input("A")).unwrap();
        test.conn
            .execute_batch(
                "DROP TABLE settings;
                 ALTER TABLE sessions DROP COLUMN from_steam;
                 ALTER TABLE games DROP COLUMN steam_log_until;
                 ALTER TABLE games DROP COLUMN position;
                 DROP INDEX games_by_riot;
                 ALTER TABLE games DROP COLUMN riot;
                 DROP TABLE board_yarns;
                 DROP TABLE board_items;
                 DROP TABLE riot_matches;
                 DROP TABLE anime_memos;
                 DROP TABLE anime_views;
                 DROP TABLE anime;
                 ALTER TABLE games DROP COLUMN achievements;
                 ALTER TABLE games DROP COLUMN achievements_total;
                 UPDATE games SET rating = 4;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        test.store = None;
        test.store = Some(Store::open(&test.dir).unwrap());
        let games = test.games().unwrap();
        assert_eq!((games.len(), games[0].rating.value()), (1, 4.));
        assert!(test.settings().unwrap().is_empty());
        test.set_setting("motion", "on").unwrap();
        test.set_setting("motion", "off").unwrap();
        let saved = test.settings().unwrap();
        assert_eq!(saved.get("motion").map(String::as_str), Some("off"));
    }

    #[test]
    fn a_new_game_was_never_played() {
        let store = TestStore::new();
        store.add_game(&input("A")).unwrap();
        let game = &store.games().unwrap()[0];
        assert_eq!((game.total_seconds, game.last_played), (0, None));
        assert!(
            store
                .add_manual_session(game.id, &played(0, 0, ""))
                .is_err()
        );
    }

    #[test]
    fn data_survives_reopening_and_delete_cascades() {
        let mut test = TestStore::new();
        let id = test.add_game(&input("A")).unwrap();
        test.set_status(id, Status::Cleared).unwrap();
        test.add_memo(Subject::Game(id), 1, "第2章").unwrap();
        test.add_manual_session(id, &played(1, 60, "")).unwrap();
        assert!(Store::open(&test.dir).is_err(), "二重に開けてはいけない");
        test.store = None;
        test.store = Some(Store::open(&test.dir).unwrap());

        assert_eq!(test.games().unwrap()[0].status, Status::Cleared);
        assert_eq!(test.memos(Subject::Game(id)).unwrap()[0].text, "第2章");
        test.delete_game(id).unwrap();
        assert!(test.sessions(id).unwrap().is_empty());
        assert!(test.memos(Subject::Game(id)).unwrap().is_empty());
    }

    #[test]
    fn covers_are_copied_replaced_and_removed() {
        let store = TestStore::new();
        let id = store.add_game(&input("A")).unwrap();
        let source = store.dir.join("source.png");
        image::RgbImage::new(1200, 1800).save(&source).unwrap();
        let cover_count = || std::fs::read_dir(store.dir.join("covers")).unwrap().count();

        for _ in 0..2 {
            let copy = copy_cover(store.covers_dir(), id, &source).unwrap();
            store.replace_cover(id, &copy).unwrap();
        }
        assert_eq!(cover_count(), 1);
        let cover = store.games().unwrap()[0].cover_path.clone().unwrap();
        assert_eq!(image::image_dimensions(cover).unwrap(), (600, 900));

        store.delete_game(id).unwrap();
        assert_eq!(cover_count(), 0);
        assert!(source.exists());
    }
}
