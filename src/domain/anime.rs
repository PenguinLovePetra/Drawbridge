//! アニメと、どこまで見たか。

use std::path::PathBuf;

use super::{Stars, search_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WatchStatus {
    Planned,
    Watching,
    Paused,
    Finished,
}

impl WatchStatus {
    pub const ALL: [WatchStatus; 4] = [
        WatchStatus::Planned,
        WatchStatus::Watching,
        WatchStatus::Paused,
        WatchStatus::Finished,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WatchStatus::Planned => "見たい",
            WatchStatus::Watching => "視聴中",
            WatchStatus::Paused => "中断",
            WatchStatus::Finished => "見終わった",
        }
    }

    /// DBに保存する値。
    pub fn key(self) -> &'static str {
        match self {
            WatchStatus::Planned => "planned",
            WatchStatus::Watching => "watching",
            WatchStatus::Paused => "paused",
            WatchStatus::Finished => "finished",
        }
    }

    pub fn from_key(key: &str) -> WatchStatus {
        let found = WatchStatus::ALL.into_iter();
        let mut found = found.filter(|status| status.key() == key);
        found.next().unwrap_or(WatchStatus::Planned)
    }
}

/// 1話の長さが分からないときの、だいたいの分数。
const USUAL_MINUTES: u32 = 24;

#[derive(Clone, Debug)]
pub struct Anime {
    pub id: i64,
    pub anilist_id: u32,
    pub title: String,
    pub cover_path: Option<PathBuf>,
    pub status: WatchStatus,
    /// 何話まで見たか。
    pub watched: u32,
    /// 全部で何話か。放送中で、まだ決まっていないこともある。
    pub episodes: Option<u32>,
    pub rating: Stars,
    /// 「2023年秋」
    pub season: String,
    pub studio: String,
    pub added_at: i64,
    pub last_watched: Option<i64>,
}

impl Anime {
    /// 「3 / 28話」
    pub fn count(&self) -> String {
        match self.episodes {
            Some(episodes) => format!("{} / {episodes}話", self.watched),
            None => format!("{}話", self.watched),
        }
    }

    /// `count` が、これから取りうる一番長い形。
    pub fn widest_count(&self) -> String {
        match self.episodes {
            Some(episodes) => format!("{episodes} / {episodes}話"),
            None => "000話".to_owned(),
        }
    }

    /// 次に見る話数。最後まで見ていれば `None`。
    pub fn next_episode(&self) -> Option<u32> {
        let next = self.watched + 1;
        (self.episodes.is_none_or(|episodes| next <= episodes)).then_some(next)
    }

    /// 見た話数を変えたときの、新しいステータス。
    pub fn status_after(&self, watched: u32) -> WatchStatus {
        match self.status {
            _ if watched > 0 && self.episodes == Some(watched) => WatchStatus::Finished,
            // 減らしたときは、まだ途中だったということ。
            WatchStatus::Finished => WatchStatus::Watching,
            _ if watched > self.watched => WatchStatus::Watching,
            status => status,
        }
    }
}

/// 検索で見つかったアニメ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundAnime {
    pub anilist_id: u32,
    pub title: String,
    /// 検索結果に出す小さい画像と、カバーにする画像。
    pub thumbnail_url: String,
    pub cover_url: String,
    /// 「TV」や「映画」
    pub format: &'static str,
    pub episodes: Option<u32>,
    pub minutes: Option<u32>,
    pub season: String,
    pub studio: String,
}

/// 見た1話。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewing {
    pub episode: u32,
    pub watched_at: i64,
}

/// 1話ごとの記録を、ゲームのプレイと同じように、時間で数える。
pub fn viewing_seconds(minutes: Option<u32>) -> i64 {
    i64::from(minutes.unwrap_or(USUAL_MINUTES)) * 60
}

/// 条件に合うものを、最近見た順に並べる。見た記録がないものは、加えたときを代わりにする。
pub fn visible_anime(anime: &[Anime], status: Option<WatchStatus>, query: &str) -> Vec<usize> {
    let query = search_key(query);
    let mut found: Vec<usize> = (0..anime.len())
        .filter(|&ix| status.is_none_or(|status| anime[ix].status == status))
        .filter(|&ix| search_key(&anime[ix].title).contains(&query))
        .collect();
    found.sort_by_key(|&ix| {
        let anime = &anime[ix];
        std::cmp::Reverse((anime.last_watched.unwrap_or(anime.added_at), anime.id))
    });
    found
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn anime(id: i64, status: WatchStatus, watched: u32, episodes: Option<u32>) -> Anime {
        Anime {
            id,
            anilist_id: id as u32,
            title: format!("アニメ{id}"),
            cover_path: None,
            status,
            watched,
            episodes,
            rating: Stars::default(),
            season: String::new(),
            studio: String::new(),
            added_at: id,
            last_watched: None,
        }
    }

    #[test]
    fn the_status_follows_what_was_watched() {
        use WatchStatus::*;
        let after = |status, from, to| anime(1, status, from, Some(12)).status_after(to);
        assert_eq!(after(Planned, 0, 1), Watching);
        assert_eq!(after(Paused, 3, 4), Watching);
        assert_eq!(after(Watching, 11, 12), Finished);
        assert_eq!(after(Finished, 12, 11), Watching);
        assert_eq!(after(Paused, 4, 3), Paused);
        let airing = anime(1, Watching, 12, None);
        assert_eq!(
            airing.status_after(13),
            Watching,
            "全話数が未定なら終わらない"
        );
        assert_eq!(airing.next_episode(), Some(13));
        assert_eq!(anime(1, Finished, 12, Some(12)).next_episode(), None);
    }

    #[test]
    fn recently_watched_anime_come_first() {
        let mut all: Vec<Anime> = (1..=3)
            .map(|id| anime(id, WatchStatus::Watching, 0, None))
            .collect();
        all[0].last_watched = Some(100);
        all[1].status = WatchStatus::Planned;
        assert_eq!(visible_anime(&all, None, ""), [0, 2, 1]);
        assert_eq!(visible_anime(&all, Some(WatchStatus::Watching), ""), [0, 2]);
        assert_eq!(visible_anime(&all, None, "あにめ3"), [2]);
    }
}
