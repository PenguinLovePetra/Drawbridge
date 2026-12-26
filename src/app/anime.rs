//! アニメの棚。

use anyhow::Result;
use gpui::{App, Context, Task};

use super::library::Library;
use crate::data::{anilist, http, store};
use crate::domain::{Activity, Anime, FoundAnime, Stars, Viewing, WatchStatus, now};

impl Library {
    pub fn anime(&self) -> &[Anime] {
        &self.anime
    }

    pub fn find_anime(&self, id: i64) -> Option<&Anime> {
        self.anime.iter().find(|anime| anime.id == id)
    }

    /// AniListで探す。
    pub fn search_anime(&self, text: String, cx: &App) -> Task<Result<Vec<FoundAnime>>> {
        cx.background_executor()
            .spawn(async move { anilist::search(&text) })
    }

    /// 検索結果に出す画像。なくても困らないので、失敗は知らせない。
    pub fn load_thumbnail(&self, url: String, cx: &App) -> Task<Option<Vec<u8>>> {
        cx.background_executor()
            .spawn(async move { http::image(&url).ok() })
    }

    /// 加えた数を返す。カバー画像は、後から届いた順に付く。
    pub fn add_anime(&mut self, found: &[FoundAnime], cx: &mut Context<Self>) -> usize {
        let added = self.edit(cx, |store| {
            let mut added = Vec::new();
            for found in found {
                if let Some(id) = store.add_anime(found)? {
                    added.push((id, found.cover_url.clone()));
                }
            }
            Ok(added)
        });
        let added = added.unwrap_or_default();
        let count = added.len();
        for (id, url) in added {
            self.load_anime_cover(id, url, cx);
        }
        count
    }

    fn load_anime_cover(&self, id: i64, url: String, cx: &mut Context<Self>) {
        if url.is_empty() {
            return;
        }
        let covers_dir = self.store().covers_dir().to_owned();
        let cover = cx.background_executor().spawn(async move {
            store::save_cover(&covers_dir, &format!("anime-{id}"), &http::image(&url)?)
        });
        cx.spawn(async move |this, cx| {
            let cover = cover.await;
            this.update(cx, |library, cx| {
                library.edit(cx, |store| store.set_anime_cover(id, &cover?));
            })
            .ok();
        })
        .detach();
    }

    /// 話数は、全話数より多くはならない。
    pub fn set_watched(&mut self, id: i64, watched: u32, cx: &mut Context<Self>) {
        let Some(anime) = self.find_anime(id).cloned() else {
            return;
        };
        let watched = watched.min(anime.episodes.unwrap_or(u32::MAX));
        self.edit(cx, |store| store.set_watched(&anime, watched, now()));
    }

    /// 「見終わった」にしたら、全話を見たことにする。
    pub fn set_watch_status(&mut self, id: i64, status: WatchStatus, cx: &mut Context<Self>) {
        let anime = self.find_anime(id).cloned();
        self.edit(cx, |store| {
            if let Some(anime) = anime
                && let (WatchStatus::Finished, Some(episodes)) = (status, anime.episodes)
                && anime.watched < episodes
            {
                store.set_watched(&anime, episodes, now())?;
            }
            store.set_watch_status(id, status)
        });
    }

    pub fn rate_anime(&mut self, id: i64, rating: Stars, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.rate_anime(id, rating));
    }

    pub fn delete_anime(&mut self, id: i64, cx: &mut Context<Self>) {
        self.edit(cx, |store| store.delete_anime(id));
    }

    /// 新しい順。
    pub fn viewings(&self, id: i64, cx: &mut Context<Self>) -> Option<Vec<Viewing>> {
        self.read(cx, |store| store.viewings(id))
    }

    /// すべてのアニメの、日ごとの記録。
    pub fn anime_activity(&self, cx: &mut Context<Self>) -> Option<Activity> {
        self.read(cx, |store| store.all_viewings())
            .map(Activity::new)
    }

    pub fn anime_url(&self, id: i64) -> Option<String> {
        Some(anilist::page_url(self.find_anime(id)?.anilist_id))
    }
}
