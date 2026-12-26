//! ゲームと、その並べ方。

use std::path::PathBuf;

use super::RiotTitle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Backlog,
    Playing,
    Paused,
    Cleared,
    Completed,
}

impl Status {
    pub const ALL: [Status; 5] = [
        Status::Backlog,
        Status::Playing,
        Status::Paused,
        Status::Cleared,
        Status::Completed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Status::Backlog => "未プレイ",
            Status::Playing => "プレイ中",
            Status::Paused => "中断",
            Status::Cleared => "クリア",
            Status::Completed => "コンプリート",
        }
    }

    /// DBに保存する値。表示名を変えても既存データが壊れないように分けている。
    pub fn key(self) -> &'static str {
        match self {
            Status::Backlog => "backlog",
            Status::Playing => "playing",
            Status::Paused => "paused",
            Status::Cleared => "cleared",
            Status::Completed => "completed",
        }
    }

    pub fn from_key(key: &str) -> Status {
        Status::ALL
            .into_iter()
            .find(|status| status.key() == key)
            .unwrap_or(Status::Backlog)
    }
}

/// 0.5刻みの、星5つまでの評価。0は評価なし。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stars(u8);

impl Stars {
    pub const COUNT: u8 = 5;
    pub const MAX: Stars = Stars(Stars::COUNT * 2);

    /// 星半分を1と数えた値から作る。保存するのもこの値。
    pub fn from_halves(halves: u8) -> Stars {
        Stars(halves.min(Stars::MAX.0))
    }

    pub fn halves(self) -> u8 {
        self.0
    }

    pub fn value(self) -> f32 {
        f32::from(self.0) / 2.
    }

    /// 左から `star` 番目（1から）の星を、いくつ塗るか。0、0.5、1のどれか。
    pub fn fill(self, star: u8) -> f32 {
        let before = star.saturating_sub(1) * 2;
        f32::from(self.0.saturating_sub(before).min(2)) / 2.
    }
}

/// Steamの実績を、いくつ解除したか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Achievements {
    pub unlocked: u32,
    /// 0にはならない。
    pub total: u32,
}

#[derive(Clone, Debug)]
pub struct Game {
    pub id: i64,
    pub title: String,
    pub exe_path: Option<PathBuf>,
    /// このフォルダ以下のexeが動いていれば、このゲームのプレイとみなす。
    pub install_dir: Option<PathBuf>,
    pub launch_args: String,
    pub steam_appid: Option<u32>,
    /// Riot Clientから起動し、対戦の記録を取り込むゲーム。
    pub riot: Option<RiotTitle>,
    pub cover_path: Option<PathBuf>,
    pub status: Status,
    /// 実績のないゲームや、Steamがまだ数えていないゲームでは `None`。
    pub achievements: Option<Achievements>,
    pub rating: Stars,
    pub added_at: i64,
    /// 取り込み前のプレイ時間と、記録した全セッションの合計。
    pub total_seconds: i64,
    pub last_played: Option<i64>,
    /// 自分で並べたときの順番。並べた後に加えたゲームは0。
    pub position: i64,
}

impl Game {
    pub fn can_launch(&self) -> bool {
        self.has_launcher() || self.exe_path.is_some()
    }

    /// SteamやRiot Clientのように、起動のしかたが決まっている。
    pub fn has_launcher(&self) -> bool {
        self.steam_appid.is_some() || self.riot.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    RecentlyPlayed,
    Title,
    PlayTime,
    Achievements,
    Rating,
    Added,
    Manual,
}

impl SortKey {
    pub const ALL: [SortKey; 7] = [
        SortKey::RecentlyPlayed,
        SortKey::Title,
        SortKey::PlayTime,
        SortKey::Achievements,
        SortKey::Rating,
        SortKey::Added,
        SortKey::Manual,
    ];

    /// 設定に保存する値。
    pub fn key(self) -> &'static str {
        match self {
            SortKey::RecentlyPlayed => "recent",
            SortKey::Title => "title",
            SortKey::PlayTime => "time",
            SortKey::Achievements => "achievements",
            SortKey::Rating => "rating",
            SortKey::Added => "added",
            SortKey::Manual => "manual",
        }
    }

    pub fn from_key(key: &str) -> Option<SortKey> {
        SortKey::ALL.into_iter().find(|sort| sort.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            SortKey::RecentlyPlayed => "最近遊んだ順",
            SortKey::Title => "タイトル順",
            SortKey::PlayTime => "プレイ時間順",
            SortKey::Achievements => "実績順",
            SortKey::Rating => "評価順",
            SortKey::Added => "追加が新しい順",
            SortKey::Manual => "自分で並べた順",
        }
    }
}

/// 大文字と小文字、全角と半角の英数字、ひらがなとカタカナを区別せずに検索するための形。
pub fn search_key(text: &str) -> String {
    text.trim()
        .chars()
        .map(|c| match c {
            '\u{3000}' => ' ',
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            '\u{3041}'..='\u{3096}' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// 検索・ステータス・並び順を適用した結果の、`games` 内の位置を返す。
/// `reversed` は、並び順の名前が表す向きの逆にする。
pub fn visible_games(
    games: &[Game],
    status: Option<Status>,
    query: &str,
    sort: SortKey,
    reversed: bool,
) -> Vec<usize> {
    let query = search_key(query);
    let mut result: Vec<usize> = (0..games.len())
        .filter(|&ix| status.is_none_or(|status| games[ix].status == status))
        .filter(|&ix| query.is_empty() || search_key(&games[ix].title).contains(&query))
        .collect();
    result.sort_by(|&a, &b| {
        let (a, b) = (&games[a], &games[b]);
        let by_title = || a.title.to_lowercase().cmp(&b.title.to_lowercase());
        // 割合で比べる。実績のないゲームは最後。
        let by_achievements = || match (a.achievements, b.achievements) {
            (Some(a), Some(b)) => {
                let share = |of: Achievements, other: Achievements| {
                    u64::from(of.unlocked) * u64::from(other.total)
                };
                share(b, a).cmp(&share(a, b))
            }
            (a, b) => b.is_some().cmp(&a.is_some()),
        };
        let by_added = || b.added_at.cmp(&a.added_at).then_with(|| b.id.cmp(&a.id));
        match sort {
            SortKey::RecentlyPlayed => b.last_played.cmp(&a.last_played).then_with(by_title),
            SortKey::Title => by_title(),
            SortKey::PlayTime => b.total_seconds.cmp(&a.total_seconds).then_with(by_title),
            SortKey::Achievements => by_achievements().then_with(by_title),
            SortKey::Rating => b.rating.cmp(&a.rating).then_with(by_title),
            SortKey::Added => by_added(),
            SortKey::Manual => a.position.cmp(&b.position).then_with(by_added),
        }
    });
    if reversed {
        result.reverse();
    }
    result
}

/// 一部だけを見せて並べ替えたとき、その順番を全体の並びに戻す。見せていないものは動かさない。
pub fn merge_order(all: &[i64], shown: &[i64]) -> Vec<i64> {
    let mut next = shown.iter();
    all.iter()
        .map(|id| match shown.contains(id) {
            true => *next.next().unwrap_or(id),
            false => *id,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: i64, title: &str, status: Status, total: i64, last: Option<i64>) -> Game {
        Game {
            id,
            title: title.into(),
            exe_path: None,
            install_dir: None,
            launch_args: String::new(),
            steam_appid: None,
            riot: None,
            cover_path: None,
            status,
            achievements: None,
            rating: Stars::default(),
            added_at: id,
            total_seconds: total,
            last_played: last,
            position: 0,
        }
    }

    #[test]
    fn filters_and_sorts() {
        let games = vec![
            game(1, "Zelda", Status::Backlog, 10, None),
            game(2, "alpha", Status::Playing, 30, Some(5)),
            game(3, "Beta", Status::Playing, 20, Some(9)),
        ];
        let all = |sort| visible_games(&games, None, "", sort, false);
        assert_eq!(all(SortKey::Title), [1, 2, 0]);
        assert_eq!(all(SortKey::PlayTime), [1, 2, 0]);
        assert_eq!(all(SortKey::RecentlyPlayed), [2, 1, 0]);
        assert_eq!(all(SortKey::Added), [2, 1, 0]);
        assert_eq!(
            visible_games(
                &games,
                Some(Status::Playing),
                " ＢET ",
                SortKey::Title,
                false
            ),
            [2]
        );
        assert_eq!(
            visible_games(&games, None, "", SortKey::Title, true),
            [0, 2, 1]
        );
    }

    #[test]
    fn achievements_are_compared_by_share() {
        let mut games: Vec<Game> = (1..=3)
            .map(|id| game(id, "A", Status::Backlog, 0, None))
            .collect();
        let of = |unlocked, total| Some(Achievements { unlocked, total });
        (games[0].achievements, games[2].achievements) = (of(20, 50), of(9, 10));
        let order = visible_games(&games, None, "", SortKey::Achievements, false);
        assert_eq!(order, [2, 0, 1]);
    }

    #[test]
    fn new_games_come_before_the_ones_arranged_by_hand() {
        let mut games: Vec<Game> = (1..=4)
            .map(|id| game(id, "A", Status::Backlog, 0, None))
            .collect();
        games[0].position = 2;
        games[1].position = 1;
        let order = visible_games(&games, None, "", SortKey::Manual, false);
        assert_eq!(order, [3, 2, 1, 0]);
    }

    #[test]
    fn arranging_a_part_keeps_the_rest_in_place() {
        assert_eq!(merge_order(&[1, 2, 3, 4, 5], &[4, 2]), [1, 4, 3, 2, 5]);
        assert_eq!(merge_order(&[1, 2, 3], &[3, 1, 2]), [3, 1, 2]);
    }

    #[test]
    fn stars_are_filled_by_halves() {
        let stars = Stars::from_halves(7);
        assert_eq!(stars.value(), 3.5);
        let fills: Vec<f32> = (1..=Stars::COUNT).map(|star| stars.fill(star)).collect();
        assert_eq!(fills, [1., 1., 1., 0.5, 0.]);
        assert_eq!(Stars::from_halves(200), Stars::MAX);
    }

    #[test]
    fn sort_keys_round_trip() {
        for sort in SortKey::ALL {
            assert_eq!(SortKey::from_key(sort.key()), Some(sort));
        }
    }

    #[test]
    fn search_ignores_width_case_and_kana() {
        assert_eq!(search_key(" ゼルダ　Ａbc "), search_key("ぜるだ aBC"));
    }

    #[test]
    fn status_keys_round_trip() {
        for status in Status::ALL {
            assert_eq!(Status::from_key(status.key()), status);
        }
    }
}
