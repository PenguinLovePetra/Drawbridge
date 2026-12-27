//! ゲームごとのコルクボード。

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use rusqlite::{OptionalExtension as _, Row, params};

use super::Store;
use crate::data::pictures;
use crate::domain::{Board, Paper, Picture, Pinned, Scrap, Spot, Yarn};

/// 表の列。写真、リンク、メモで、使う列が違う。
struct Columns<'a> {
    kind: &'static str,
    text: &'a str,
    url: Option<&'a str>,
    paper: Option<&'static str>,
    picture: Option<String>,
    ratio: Option<f32>,
}

impl Columns<'_> {
    fn of(scrap: &Scrap) -> Columns<'_> {
        let (kind, text, url, paper, picture) = match scrap {
            Scrap::Photo { picture, caption } => ("photo", caption, None, None, Some(picture)),
            Scrap::Link {
                url,
                title,
                picture,
            } => ("link", title, Some(url.as_str()), None, picture.as_ref()),
            Scrap::Note { text, paper } => ("note", text, None, Some(paper.key()), None),
        };
        Columns {
            kind,
            text,
            url,
            paper,
            picture: picture.and_then(|picture| {
                let name = picture.file.file_name()?;
                Some(name.to_string_lossy().into_owned())
            }),
            ratio: picture.map(|picture| picture.ratio),
        }
    }
}

/// 知らない種類や、画像の名前のない写真は `None`。
fn read_scrap(row: &Row, pictures_dir: &Path) -> rusqlite::Result<Option<Scrap>> {
    let kind: String = row.get("kind")?;
    let text: String = row.get("text")?;
    let ratio: Option<f32> = row.get("ratio")?;
    let picture = row.get::<_, Option<String>>("picture")?.map(|name| {
        let file = pictures_dir.join(name);
        Picture {
            small: pictures::small_path(&file),
            file,
            ratio: ratio.unwrap_or(1.),
        }
    });
    Ok(match kind.as_str() {
        "photo" => picture.map(|picture| Scrap::Photo {
            picture,
            caption: text,
        }),
        "link" => Some(Scrap::Link {
            url: row.get::<_, Option<String>>("url")?.unwrap_or_default(),
            title: text,
            picture,
        }),
        "note" => Some(Scrap::Note {
            text,
            paper: Paper::from_key(&row.get::<_, Option<String>>("paper")?.unwrap_or_default()),
        }),
        _ => None,
    })
}

impl Store {
    pub fn pictures_dir(&self) -> &Path {
        &self.pictures_dir
    }

    pub fn board(&self, game_id: i64) -> Result<Board> {
        let mut found = self.conn.prepare_cached(
            "SELECT id, x, y, kind, text, url, paper, picture, ratio FROM board_items
             WHERE game_id = ?1 ORDER BY stack, id",
        )?;
        let mut rows = found.query([game_id])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            if let Some(scrap) = read_scrap(row, &self.pictures_dir)? {
                items.push(Pinned {
                    id: row.get("id")?,
                    spot: Spot::new(row.get("x")?, row.get("y")?),
                    scrap,
                });
            }
        }
        let mut found = self.conn.prepare_cached(
            "SELECT from_id, to_id FROM board_yarns
             JOIN board_items ON board_items.id = from_id WHERE game_id = ?1
             ORDER BY from_id, to_id",
        )?;
        let yarns = found
            .query_map([game_id], |row| {
                Ok(Yarn {
                    from: row.get(0)?,
                    to: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Board { items, yarns })
    }

    /// いちばん手前に貼る。
    pub fn pin(&self, game_id: i64, spot: Spot, scrap: &Scrap) -> Result<i64> {
        self.insert_pinned(game_id, None, spot, scrap)?;
        Ok(self.conn.last_insert_rowid())
    }

    fn insert_pinned(
        &self,
        game_id: i64,
        id: Option<i64>,
        spot: Spot,
        scrap: &Scrap,
    ) -> Result<()> {
        let columns = Columns::of(scrap);
        self.conn.execute(
            "INSERT INTO board_items
                (id, game_id, x, y, stack, kind, text, url, paper, picture, ratio)
             VALUES (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(stack), 0) + 1 FROM board_items),
                     ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                game_id,
                spot.x,
                spot.y,
                columns.kind,
                columns.text,
                columns.url,
                columns.paper,
                columns.picture,
                columns.ratio
            ],
        )?;
        Ok(())
    }

    /// 動かしたものは、手前に来る。
    pub fn move_pinned(&self, id: i64, spot: Spot) -> Result<()> {
        self.conn.execute(
            "UPDATE board_items
             SET x = ?2, y = ?3, stack = (SELECT MAX(stack) + 1 FROM board_items)
             WHERE id = ?1",
            params![id, spot.x, spot.y],
        )?;
        Ok(())
    }

    /// 中身を書き換える。場所と紐は、そのまま残る。
    pub fn change_scrap(&self, id: i64, scrap: &Scrap) -> Result<()> {
        let columns = Columns::of(scrap);
        self.conn.execute(
            "UPDATE board_items
             SET kind = ?2, text = ?3, url = ?4, paper = ?5, picture = ?6, ratio = ?7
             WHERE id = ?1",
            params![
                id,
                columns.kind,
                columns.text,
                columns.url,
                columns.paper,
                columns.picture,
                columns.ratio
            ],
        )?;
        Ok(())
    }

    /// 付いていた紐も外れる。画像のファイルは、元に戻せるように、次に開くまで残しておく。
    pub fn unpin(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM board_items WHERE id = ?1", [id])?;
        Ok(())
    }

    /// 外したものを、付いていた紐と一緒に戻す。
    pub fn restore_pinned(&self, game_id: i64, item: &Pinned, yarns: &[Yarn]) -> Result<()> {
        self.insert_pinned(game_id, Some(item.id), item.spot, &item.scrap)?;
        yarns.iter().try_for_each(|&yarn| self.tie(yarn))
    }

    /// 結ぶ相手がもうなければ、何もしない。
    pub fn tie(&self, yarn: Yarn) -> Result<()> {
        self.conn.execute(
            "INSERT INTO board_yarns (from_id, to_id)
             SELECT a.id, b.id FROM board_items a JOIN board_items b ON a.game_id = b.game_id
             WHERE a.id = ?1 AND b.id = ?2
             ON CONFLICT DO NOTHING",
            params![yarn.from, yarn.to],
        )?;
        Ok(())
    }

    pub fn untie(&self, yarn: Yarn) -> Result<()> {
        self.conn.execute(
            "DELETE FROM board_yarns WHERE from_id = ?1 AND to_id = ?2",
            params![yarn.from, yarn.to],
        )?;
        Ok(())
    }

    /// もう貼っていない画像を片付ける。
    pub(super) fn sweep_pictures(&self) -> Result<()> {
        let mut used = self
            .conn
            .prepare("SELECT picture FROM board_items WHERE picture IS NOT NULL")?;
        let used: HashSet<String> = used
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let used: HashSet<_> = used
            .iter()
            .flat_map(|name| {
                let file = self.pictures_dir.join(name);
                [pictures::small_path(&file), file]
            })
            .collect();
        for entry in std::fs::read_dir(&self.pictures_dir)?.flatten() {
            let path = entry.path();
            if path.is_file() && pictures::is_ours(&path) && !used.contains(&path) {
                // 残っても害はないので、消せなくても続ける。
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(())
    }

    /// まだ貼ってあるときだけ、いまの中身を返す。
    pub fn scrap(&self, id: i64) -> Result<Option<Scrap>> {
        let mut found = self.conn.prepare_cached(
            "SELECT kind, text, url, paper, picture, ratio FROM board_items WHERE id = ?1",
        )?;
        let scrap = found
            .query_row([id], |row| read_scrap(row, &self.pictures_dir))
            .optional()?;
        Ok(scrap.flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{TestStore, input};
    use super::*;

    fn note(text: &str) -> Scrap {
        Scrap::Note {
            text: text.into(),
            paper: Paper::Blue,
        }
    }

    fn png() -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let picture = image::RgbImage::new(40, 20);
        let written = picture.write_to(&mut bytes, image::ImageFormat::Png);
        written.unwrap();
        bytes.into_inner()
    }

    #[test]
    fn what_is_pinned_comes_back_with_its_yarn() {
        let store = TestStore::new();
        let game = store.add_game(&input("A")).unwrap();
        let other = store.add_game(&input("B")).unwrap();
        let picture = pictures::keep(store.pictures_dir(), &png()).unwrap();
        assert_eq!(picture.ratio, 0.5);
        let photo = Scrap::Photo {
            picture: picture.clone(),
            caption: "ボス".into(),
        };
        let link = Scrap::Link {
            url: "https://example.com/".into(),
            title: "攻略".into(),
            picture: None,
        };
        let a = store.pin(game, Spot::new(1.5, -2.), &photo).unwrap();
        let b = store.pin(game, Spot::default(), &link).unwrap();
        let c = store.pin(game, Spot::default(), &note("右の道")).unwrap();
        let far = store.pin(other, Spot::default(), &note("")).unwrap();
        let yarn = Yarn::new(b, a).unwrap();
        store.tie(yarn).unwrap();
        store.tie(yarn).unwrap();
        store.tie(Yarn::new(a, far).unwrap()).unwrap();
        let board = store.board(game).unwrap();
        assert_eq!(
            board.yarns,
            [yarn],
            "2回結んでも、別のゲームと結んでも増えない"
        );
        let scraps: Vec<_> = board.items.iter().map(|item| &item.scrap).collect();
        assert_eq!(scraps, [&photo, &link, &note("右の道")]);
        assert_eq!(board.items[0].spot, Spot::new(1.5, -2.));

        store.move_pinned(a, Spot::new(9., 9.)).unwrap();
        let order = |board: &Board| board.items.iter().map(|item| item.id).collect::<Vec<_>>();
        let board = store.board(game).unwrap();
        assert_eq!(order(&board), [b, c, a], "動かすと手前に来る");

        let item = board.item(a).unwrap().clone();
        store.unpin(a).unwrap();
        assert!(store.board(game).unwrap().yarns.is_empty());
        assert_eq!(store.scrap(a).unwrap(), None);
        store.restore_pinned(game, &item, &board.yarns).unwrap();
        assert_eq!(store.board(game).unwrap(), board);
        store.untie(yarn).unwrap();
        assert!(store.board(game).unwrap().yarns.is_empty());
    }

    #[test]
    fn only_pictures_that_are_no_longer_pinned_are_swept() {
        let store = TestStore::new();
        let game = store.add_game(&input("A")).unwrap();
        let pin = || {
            let picture = pictures::keep(store.pictures_dir(), &png()).unwrap();
            let caption = String::new();
            let scrap = Scrap::Photo {
                picture: picture.clone(),
                caption,
            };
            (store.pin(game, Spot::default(), &scrap).unwrap(), picture)
        };
        let ((_, kept), (id, removed)) = (pin(), pin());
        assert_ne!(kept.file, removed.file);
        let stranger = store.pictures_dir().join("自分で置いた写真.png");
        std::fs::write(&stranger, "").unwrap();
        store.unpin(id).unwrap();
        assert!(removed.file.is_file(), "元に戻せるように、すぐには消さない");
        store.sweep_pictures().unwrap();
        assert!(kept.file.is_file() && kept.small.is_file());
        assert!(!removed.file.exists() && !removed.small.exists());
        assert!(
            stranger.is_file(),
            "このアプリが作っていないファイルには触らない"
        );
    }
}
