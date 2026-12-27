//! ゲームやアニメに1枚ずつある、ボード。

use std::path::PathBuf;

use anyhow::Result;
use gpui::{App, AppContext as _, Context, Task};
use image::RgbaImage;

use super::library::Library;
use crate::data::{pictures, preview, screenshots};
use crate::domain::{
    Board, Paper, Pinned, Scrap, Screenshot, Spot, Subject, Yarn, link_in, play_times, site_of,
    spread, viewing_times,
};

/// 貼る画像。
pub enum PictureSource {
    File(PathBuf),
    /// クリップボードの中身。
    Bytes(Vec<u8>),
}

/// 外したもの。元に戻すときに使う。
#[derive(Clone)]
pub struct Unpinned {
    subject: Subject,
    item: Pinned,
    yarns: Vec<Yarn>,
}

impl Library {
    pub fn board(&self, subject: Subject, cx: &mut Context<Self>) -> Option<Board> {
        self.read(cx, |store| store.board(subject))
    }

    fn pin(
        &mut self,
        subject: Subject,
        near: Spot,
        scrap: &Scrap,
        cx: &mut Context<Self>,
    ) -> Option<i64> {
        self.edit(cx, |store| {
            let spot = store.board(subject)?.free_spot(near);
            store.pin(subject, spot, scrap)
        })
    }

    /// 貼り付けた文字。URLならリンクに、ほかはメモになる。
    pub fn pin_text(&mut self, subject: Subject, near: Spot, text: &str, cx: &mut Context<Self>) {
        match link_in(text) {
            Some(url) => self.pin_link(subject, near, url, cx),
            None => {
                self.pin_note(subject, near, text, Paper::default(), cx);
            }
        }
    }

    /// 貼れたら `true`。
    pub fn pin_note(
        &mut self,
        subject: Subject,
        near: Spot,
        text: &str,
        paper: Paper,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = text.trim().replace("\r\n", "\n");
        !text.is_empty()
            && self
                .pin(subject, near, &Scrap::Note { text, paper }, cx)
                .is_some()
    }

    /// 先に貼っておき、題名と絵は、分かったところで付ける。
    pub fn pin_link(&mut self, subject: Subject, near: Spot, url: String, cx: &mut Context<Self>) {
        let scrap = Scrap::Link {
            title: site_of(&url).to_owned(),
            url: url.clone(),
            picture: None,
        };
        let Some(id) = self.pin(subject, near, &scrap, cx) else {
            return;
        };
        let dir = self.store().pictures_dir().to_owned();
        let found = cx.background_executor().spawn(async move {
            let found = preview::preview(&url)?;
            // 絵が壊れていても、題名は使う。
            let picture = found.picture;
            let picture = picture.and_then(|bytes| pictures::keep(&dir, &bytes).ok());
            anyhow::Ok((found.title, picture))
        });
        cx.spawn(async move |this, cx| {
            // 読めないページもあるので、そのときはURLのまま残す。
            let Ok((title, picture)) = found.await else {
                return;
            };
            this.update(cx, |library, cx| {
                library.edit(cx, |store| {
                    // 調べている間に、外したり名前を変えたりしたかもしれない。
                    if store.scrap(id)?.as_ref() != Some(&scrap) {
                        return Ok(());
                    }
                    let Scrap::Link {
                        url, title: old, ..
                    } = scrap
                    else {
                        return Ok(());
                    };
                    let title = title.unwrap_or(old);
                    store.change_scrap(
                        id,
                        &Scrap::Link {
                            url,
                            title,
                            picture,
                        },
                    )
                });
            })
            .ok();
        })
        .detach();
    }

    /// 画像を写し終えたものから順に貼る。
    pub fn pin_pictures(
        &self,
        subject: Subject,
        near: Spot,
        sources: Vec<PictureSource>,
        cx: &mut Context<Self>,
    ) {
        let dir = self.store().pictures_dir().to_owned();
        let count = sources.len();
        cx.spawn(async move |this, cx| {
            for (ix, source) in sources.into_iter().enumerate() {
                let dir = dir.clone();
                let kept = cx.background_executor().spawn(async move {
                    match source {
                        PictureSource::File(path) => pictures::keep_file(&dir, &path),
                        PictureSource::Bytes(bytes) => pictures::keep(&dir, &bytes),
                    }
                });
                let kept = kept.await;
                let pinned = this.update(cx, |library, cx| {
                    let Some(picture) = library.report(kept, cx) else {
                        return;
                    };
                    let caption = String::new();
                    let spot = spread(near, ix, count);
                    library.pin(subject, spot, &Scrap::Photo { picture, caption }, cx);
                });
                if pinned.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn move_pinned(&mut self, id: i64, spot: Spot, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.move_pinned(id, spot));
    }

    /// 写真の説明、リンクの名前、メモの中身を書き直す。メモは、空にはできない。
    pub fn rewrite(
        &mut self,
        item: &Pinned,
        new: &str,
        paper: Paper,
        cx: &mut Context<Self>,
    ) -> bool {
        let new = new.trim();
        let scrap = match item.scrap.clone() {
            Scrap::Photo { picture, .. } => Scrap::Photo {
                picture,
                caption: new.to_owned(),
            },
            Scrap::Link { url, picture, .. } => Scrap::Link {
                title: match new {
                    "" => site_of(&url).to_owned(),
                    _ => new.to_owned(),
                },
                url,
                picture,
            },
            Scrap::Note { .. } if new.is_empty() => return false,
            Scrap::Note { .. } => Scrap::Note {
                text: new.to_owned(),
                paper,
            },
        };
        self.edit(cx, |store| store.change_scrap(item.id, &scrap))
            .is_some()
    }

    pub fn unpin(&mut self, subject: Subject, id: i64, cx: &mut Context<Self>) -> Option<Unpinned> {
        let board = self.board(subject, cx)?;
        let item = board.item(id)?.clone();
        self.edit(cx, |store| store.unpin(id))?;
        let mut yarns = board.yarns;
        yarns.retain(|yarn| yarn.holds(id));
        Some(Unpinned {
            subject,
            item,
            yarns,
        })
    }

    pub fn restore_pinned(&mut self, unpinned: &Unpinned, cx: &mut Context<Self>) {
        let Unpinned {
            subject,
            item,
            yarns,
        } = unpinned;
        self.edit(cx, |store| store.restore_pinned(*subject, item, yarns));
    }

    pub fn tie(&mut self, yarn: Yarn, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.tie(yarn));
    }

    pub fn untie(&mut self, yarn: Yarn, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.untie(yarn));
    }

    /// ボードや詳細の見出しに出す、持ち主の名前。
    pub fn title_of(&self, subject: Subject) -> Option<&str> {
        match subject {
            Subject::Game(id) => self.game(id).map(|game| game.title.as_str()),
            Subject::Anime(id) => self.find_anime(id).map(|anime| anime.title.as_str()),
        }
    }

    /// PCに残っている、このゲームやアニメのスクリーンショット。
    pub fn find_screenshots(
        &self,
        subject: Subject,
        cx: &mut Context<Self>,
    ) -> Task<Vec<Screenshot>> {
        let (game, times) = match subject {
            Subject::Game(id) => (
                self.game(id).cloned(),
                self.sessions(id, cx).map(play_times),
            ),
            Subject::Anime(id) => (None, self.viewings(id, cx).map(viewing_times)),
        };
        let Some(times) = times else {
            return Task::ready(Vec::new());
        };
        cx.background_spawn(async move { screenshots::find(game.as_ref(), &times) })
    }
}

/// 一覧に並べるための、小さな見本。
pub fn picture_sample(path: PathBuf, size: (u32, u32), cx: &App) -> Task<Result<RgbaImage>> {
    cx.background_executor()
        .spawn(async move { pictures::sample(&path, size.0, size.1) })
}
