//! アニメの棚。

use std::path::PathBuf;

use anyhow::Result;
use gpui::{App, Context, Task};

use super::library::Library;
use crate::data::{anilist, http, store, watch_history};
use crate::domain::{
    Activity, Anime, FoundAnime, MatchedAnime, Stars, Viewing, WatchStatus, WatchedWork,
    match_work, now,
};

/// 視聴履歴の作品を、一度に探す数。
pub const WORKS_AT_ONCE: usize = anilist::AT_ONCE;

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

    /// 配信サービスから書き出した視聴履歴のファイルを読む。
    pub fn read_watch_history(&self, path: PathBuf, cx: &App) -> Task<Result<Vec<WatchedWork>>> {
        cx.background_executor()
            .spawn(async move { watch_history::read(&path) })
    }

    /// 履歴の作品をAniListで探す。一度に渡すのは `WORKS_AT_ONCE` まで。
    pub fn match_works(
        &self,
        works: Vec<WatchedWork>,
        cx: &App,
    ) -> Task<Result<Vec<MatchedAnime>>> {
        cx.background_executor().spawn(async move {
            let names: Vec<&str> = works.iter().map(|work| &*work.name).collect();
            let found = anilist::search_all(&names)?;
            let matched = works.iter().zip(&found);
            Ok(matched
                .flat_map(|(work, found)| match_work(work, found))
                .collect())
        })
    }

    /// 選んだ視聴履歴を加える。加えた作品の数と、記録した話の数を返す。
    pub fn import_viewings(
        &mut self,
        matched: &[&MatchedAnime],
        cx: &mut Context<Self>,
    ) -> (usize, usize) {
        let found: Vec<FoundAnime> = matched.iter().map(|one| one.anime.clone()).collect();
        let added = self.add_anime(&found, cx);
        let episodes = self.edit(cx, |store| {
            let mut episodes = 0;
            for one in matched {
                // 同じ作品が2つに分かれていることがあるので、そのつど読み直す。
                let anime = store.anime()?;
                let anime = anime
                    .iter()
                    .find(|anime| anime.anilist_id == one.anime.anilist_id);
                if let Some(anime) = anime {
                    episodes += store.import_viewings(anime, &one.viewings)?;
                }
            }
            Ok(episodes)
        });
        (added, episodes.unwrap_or_default())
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
