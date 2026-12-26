//! 配信サービスの視聴履歴と、アニメとの突き合わせ。

use std::collections::BTreeMap;

use super::{FoundAnime, Viewing, search_key};

/// 履歴にあった1回の視聴。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    pub title: String,
    /// 話の名前。映画では空。
    pub episode: String,
    pub watched_at: i64,
}

/// 履歴の中の1作品（シーズンごと）。アニメとは限らない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchedWork {
    /// 履歴に書いてあった名前。
    pub title: String,
    /// シーズンの番号を除いた名前。探すときに使う。
    pub name: String,
    pub season: Option<u32>,
    pub movie: bool,
    /// 話の順。
    pub viewings: Vec<Viewing>,
}

/// 突き合わせた結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchedAnime {
    pub anime: FoundAnime,
    pub viewings: Vec<Viewing>,
    /// 履歴に書いてあった名前。
    pub title: String,
    /// 名前もシーズンも合っている。
    pub certain: bool,
}

/// 作品名を、名前とシーズンとクールに分けたもの。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Name {
    name: String,
    season: Option<u32>,
    part: Option<u32>,
}

impl Name {
    fn read(title: &str) -> Name {
        let text = without_notes(title);
        let (text, part) = take_number(&text, PARTS);
        let (text, season) = take_number(&text, SEASONS);
        let (text, season) = match season {
            Some(season) => (text, Some(season)),
            None => take_roman(&text),
        };
        let edges = |c: char| c.is_whitespace() || "-–—:：,、".contains(c);
        let name = text.trim_matches(edges);
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        Name { name, season, part }
    }

    /// 記号や空白の違いを無視して比べる形。
    fn key(&self) -> String {
        letters(&self.name)
    }
}

fn letters(text: &str) -> String {
    let key = search_key(text);
    key.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// 数字の前と後ろに付く言葉。
type Around = (&'static str, &'static str);

const SEASONS: &[Around] = &[
    ("第", "シーズン"),
    ("第", "期"),
    ("シーズン", ""),
    ("season", ""),
    ("", "stseason"),
    ("", "ndseason"),
    ("", "rdseason"),
    ("", "thseason"),
    ("", "期"),
];
const PARTS: &[Around] = &[
    ("第", "クール"),
    ("part.", ""),
    ("part", ""),
    ("パート", ""),
];
const EPISODES: &[Around] = &[
    ("第", "話"),
    ("第", "回"),
    ("エピソード", ""),
    ("episode", ""),
    ("ep.", ""),
    ("#", ""),
    ("", "話"),
];

/// 1文字ずつ、比べやすい形にする。長さは変わらない。
fn plain(c: char) -> char {
    search_key(&c.to_string()).chars().next().unwrap_or(c)
}

/// `around` に挟まれた数字と、それを除いた残り。間の空白は無視する。
fn take_number(text: &str, around: &[Around]) -> (String, Option<u32>) {
    let chars: Vec<char> = text.chars().collect();
    let keys: Vec<char> = chars.iter().copied().map(plain).collect();
    for &(before, after) in around {
        for start in 0..keys.len() {
            let Some(end) = skip(&keys, start, before) else {
                continue;
            };
            // 「season」の途中や、数字の途中からは始めない。
            let glued = start.checked_sub(1).is_some_and(|last| {
                let last = keys[last];
                match keys[start].is_ascii_alphabetic() {
                    true => last.is_ascii_alphabetic(),
                    false => before.is_empty() && is_digit(last),
                }
            });
            if glued {
                continue;
            }
            let digits = keys[end..].iter().take_while(|&&c| is_digit(c)).count();
            let number: String = keys[end..end + digits].iter().collect();
            let Some(number) = read_number(&number) else {
                continue;
            };
            let Some(end) = skip(&keys, end + digits, after) else {
                continue;
            };
            let rest = chars[..start].iter().chain(&[' ']).chain(&chars[end..]);
            return (rest.collect(), Some(number));
        }
    }
    (text.to_owned(), None)
}

/// `keys` の `start` から `word` が続いていれば、その次の位置。
fn skip(keys: &[char], start: usize, word: &str) -> Option<usize> {
    let mut at = start;
    let spaces = |at: usize| keys[at..].iter().take_while(|&&c| c == ' ').count();
    for c in word.chars().map(plain) {
        if at > start {
            at += spaces(at);
        }
        if keys.get(at) != Some(&c) {
            return None;
        }
        at += 1;
    }
    Some(at + if word.is_empty() { 0 } else { spaces(at) })
}

const KANJI: &str = "〇一二三四五六七八九";

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || c == '十' || KANJI.contains(c)
}

/// 「12」や「十二」。
fn read_number(text: &str) -> Option<u32> {
    if let Ok(number) = text.parse() {
        return (number > 0).then_some(number);
    }
    let digit = |c: char| KANJI.chars().position(|kanji| kanji == c);
    let mut number = 0;
    let mut last = None;
    for c in text.chars() {
        match c {
            '十' => {
                number += last.take().unwrap_or(1) * 10;
            }
            c => last = Some(last.map_or(0, |last| last * 10) + digit(c)?),
        }
    }
    let number = number + last.unwrap_or(0);
    u32::try_from(number).ok().filter(|&number| number > 0)
}

/// 「無職転生Ⅱ」の「Ⅱ」や、最後の「II」。
fn take_roman(text: &str) -> (String, Option<u32>) {
    const ROMAN: [(char, u32); 5] = [('Ⅱ', 2), ('Ⅲ', 3), ('Ⅳ', 4), ('Ⅴ', 5), ('Ⅵ', 6)];
    for (roman, number) in ROMAN {
        if text.contains(roman) {
            return (text.replacen(roman, " ", 1), Some(number));
        }
    }
    for (roman, number) in [(" III", 3), (" II", 2), (" IV", 4)] {
        if let Some(rest) = text.trim_end().strip_suffix(roman) {
            return (rest.to_owned(), Some(number));
        }
    }
    (text.to_owned(), None)
}

/// 「（字幕版）」「[吹替版]」「(dアニメストア)」のような、作品名ではない書き添えを除く。
fn without_notes(title: &str) -> String {
    const NOTES: [&str; 9] = [
        "字幕",
        "吹替",
        "吹き替え",
        "アニメストア",
        "4k",
        "uhd",
        "dub",
        "sub",
        "版",
    ];
    let mut text = title.trim().to_owned();
    for (open, close) in [('(', ')'), ('（', '）'), ('[', ']'), ('【', '】')] {
        let mut from = 0;
        while let Some(start) = text[from..].find(open).map(|at| at + from)
            && let Some(end) = text[start..].find(close).map(|at| at + start)
        {
            let inside = search_key(&text[start + open.len_utf8()..end]);
            match NOTES.iter().any(|&note| inside.contains(&search_key(note))) {
                true => text.replace_range(start..end + close.len_utf8(), " "),
                false => from = end + close.len_utf8(),
            }
        }
    }
    text
}

fn episode_number(episode: &str) -> Option<u32> {
    take_number(episode, EPISODES).1
}

/// 「作品: シーズン: 話」のように1つに書かれた名前を分ける。`repeats` は、
/// 同じ前半を持つ行がほかにもあるか。
pub fn split_title(full: &str, repeats: impl Fn(&str) -> bool) -> (String, String) {
    let full = full.replace("： ", ": ").replace('：', ": ");
    let parts: Vec<&str> = full.split(": ").collect();
    let is_season = |part: &str| {
        let words = [
            "編",
            "章",
            "リミテッドシリーズ",
            "limited series",
            "collection",
        ];
        let key = search_key(part);
        take_number(part, SEASONS).1.is_some() || words.iter().any(|word| key.ends_with(word))
    };
    // 話の名前にも「:」が入ることがあるので、シーズンの場所を先に探す。
    let season = (1..parts.len().saturating_sub(1)).find(|&ix| is_season(parts[ix]));
    let cut = season.map(|ix| ix + 1).or_else(|| {
        (1..parts.len()).find(|&ix| {
            let before = parts[..ix].join(": ");
            episode_number(parts[ix]).is_some() || repeats(&before)
        })
    });
    match cut {
        Some(cut) => (parts[..cut].join(" "), parts[cut..].join(": ")),
        None => (full, String::new()),
    }
}

/// 1回ずつの記録を、作品ごとにまとめる。最近見た作品から並べる。
pub fn group_watched(watched: Vec<Watched>) -> Vec<WatchedWork> {
    /// 話の名前と、最初に見た時刻。
    type Episodes = BTreeMap<String, i64>;
    /// 名前、シーズン、クール、映画かどうか。同じなら同じ作品。
    type Key = (String, Option<u32>, Option<u32>, bool);
    let mut works: BTreeMap<Key, (String, Episodes)> = BTreeMap::new();
    for item in watched {
        let name = Name::read(&item.title);
        let movie = item.episode.is_empty();
        let key = (name.key(), name.season, name.part, movie);
        let (_, episodes) = works
            .entry(key)
            .or_insert_with(|| (item.title.clone(), Episodes::new()));
        let first = episodes.entry(item.episode).or_insert(item.watched_at);
        *first = item.watched_at.min(*first);
    }
    let mut works: Vec<WatchedWork> = works
        .into_iter()
        .filter(|((key, ..), _)| !key.is_empty())
        .map(|((.., movie), (title, episodes))| {
            let name = Name::read(&title);
            WatchedWork {
                name: name.name,
                season: name.season,
                movie,
                viewings: number_episodes(episodes),
                title,
            }
        })
        .collect();
    works.sort_by_key(|work| {
        let last = work.viewings.iter().map(|viewing| viewing.watched_at);
        std::cmp::Reverse(last.max())
    });
    works
}

/// 話の名前に番号がなければ、見た順を番号にする。
fn number_episodes(episodes: BTreeMap<String, i64>) -> Vec<Viewing> {
    let mut numbered: BTreeMap<u32, i64> = BTreeMap::new();
    for (name, &watched_at) in &episodes {
        if let Some(episode) = episode_number(name) {
            let first = numbered.entry(episode).or_insert(watched_at);
            *first = watched_at.min(*first);
        }
    }
    if numbered.is_empty() {
        let mut order: Vec<i64> = episodes.into_values().collect();
        order.sort_unstable();
        numbered = (1..).zip(order).collect();
    }
    numbered
        .into_iter()
        .map(|(episode, watched_at)| Viewing {
            episode,
            watched_at,
        })
        .collect()
}

/// 検索で見つかったものから、履歴の作品に当たるものを選ぶ。
/// 履歴では1つのシーズンが、分割クールのときは2つ以上に分かれる。
pub fn match_work(work: &WatchedWork, found: &[FoundAnime]) -> Vec<MatchedAnime> {
    let key = letters(&work.name);
    let season = work.season.unwrap_or(1);
    let mut series: Vec<(&FoundAnime, Name)> = found
        .iter()
        .filter(|anime| anime.format != "MV" && (anime.format == "映画") == work.movie)
        .map(|anime| (anime, Name::read(&anime.title)))
        .filter(|(_, name)| {
            let name = name.key();
            name == key || (name.starts_with(&key) && !name.ends_with("pv"))
        })
        .collect();
    // 登録された順は、ほぼ放送の順。
    series.sort_by_key(|(anime, name)| (name.part.unwrap_or(1), anime.anilist_id));
    let same = |name: &Name| name.key() == key && name.season.unwrap_or(1) == season;
    let exact: Vec<&FoundAnime> = series
        .iter()
        .filter(|(_, name)| same(name))
        .map(|&(anime, _)| anime)
        .collect();
    let certain = !exact.is_empty();
    let chosen = match certain {
        true => exact,
        false => {
            // 「死滅回游」のように、番号ではなく名前の付いたシーズンは、順番で当てる。
            let seasons = series
                .iter()
                .filter(|(anime, name)| {
                    (work.movie || matches!(anime.format, "TV" | "配信"))
                        && name.part.unwrap_or(1) == 1
                })
                .nth(season as usize - 1);
            seasons.map(|&(anime, _)| anime).into_iter().collect()
        }
    };
    let mut rest = work.viewings.clone();
    let mut matched = Vec::new();
    for anime in chosen {
        let last = match work.movie {
            true => 1,
            false => anime.episodes.unwrap_or(u32::MAX),
        };
        let (here, after): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|viewing| viewing.episode <= last);
        rest = after;
        for viewing in &mut rest {
            viewing.episode -= last;
        }
        if !here.is_empty() {
            matched.push(MatchedAnime {
                anime: anime.clone(),
                viewings: here,
                title: work.title.clone(),
                certain,
            });
        }
    }
    // 話数が余るのは、同じ名前の実写ドラマのような、別の作品のとき。
    if !rest.is_empty() {
        for one in &mut matched {
            one.certain = false;
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(anilist_id: u32, title: &str, format: &'static str, episodes: u32) -> FoundAnime {
        FoundAnime {
            anilist_id,
            title: title.into(),
            thumbnail_url: String::new(),
            cover_url: String::new(),
            format,
            episodes: (episodes > 0).then_some(episodes),
            minutes: None,
            season: String::new(),
            studio: String::new(),
        }
    }

    fn work(title: &str, episodes: &[u32]) -> WatchedWork {
        let watched = episodes.iter().map(|&episode| Watched {
            title: title.into(),
            episode: format!("第{episode}話"),
            watched_at: 1000 + i64::from(episode),
        });
        group_watched(watched.collect()).remove(0)
    }

    #[test]
    fn seasons_are_told_apart_from_names() {
        let read = |title| {
            let name = Name::read(title);
            (name.name, name.season, name.part)
        };
        let expect = |name: &str, season, part| (name.to_owned(), season, part);
        assert_eq!(
            read("葬送のフリーレン 第2期"),
            expect("葬送のフリーレン", Some(2), None)
        );
        assert_eq!(
            read("進撃の巨人 Season３ Part.2"),
            expect("進撃の巨人", Some(3), Some(2))
        );
        assert_eq!(
            read("進撃の巨人 シーズン 3（字幕版）"),
            expect("進撃の巨人", Some(3), None)
        );
        assert_eq!(
            read("Re:ゼロから始める異世界生活 2nd Season Part 2"),
            expect("Re:ゼロから始める異世界生活", Some(2), Some(2))
        );
        assert_eq!(
            read("無職転生Ⅱ ～異世界行ったら本気だす～ 第2クール").1,
            Some(2)
        );
        assert_eq!(
            read("The Terminal List - Season 1"),
            expect("The Terminal List", Some(1), None)
        );
        assert_eq!(
            read("【推しの子】第3期"),
            expect("【推しの子】", Some(3), None)
        );
        assert_eq!(read("日本三國"), expect("日本三國", None, None));
        assert_eq!(read("86―エイティシックス―").1, None);
        assert_eq!(read("四月は君の嘘"), expect("四月は君の嘘", None, None));
    }

    #[test]
    fn episode_numbers_are_read() {
        assert_eq!(episode_number("第12話 本物の勇者"), Some(12));
        assert_eq!(episode_number("第十二話　本物の勇者"), Some(12));
        assert_eq!(episode_number("＃３ 殺人鬼"), Some(3));
        assert_eq!(episode_number("Episode 1: INHERENT RESOLVE"), Some(1));
        assert_eq!(episode_number("エピソード 4"), Some(4));
        assert_eq!(episode_number("オペレーション〈梟〉"), None);
    }

    #[test]
    fn one_line_titles_are_split() {
        let split = |full| split_title(full, |before| before == "ダンジョン飯");
        let expect = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            split("葬送のフリーレン: シーズン1: 旅立ち"),
            expect("葬送のフリーレン シーズン1", "旅立ち")
        );
        assert_eq!(
            split("鬼滅の刃: 遊郭編: 音柱"),
            expect("鬼滅の刃 遊郭編", "音柱")
        );
        assert_eq!(
            split("ダンジョン飯: 水炊き"),
            expect("ダンジョン飯", "水炊き")
        );
        assert_eq!(split("サイコ: 第3話: 夜"), expect("サイコ", "第3話: 夜"));
        assert_eq!(split("劇場版: 名前"), expect("劇場版: 名前", ""));
    }

    #[test]
    fn works_keep_the_first_time_of_each_episode() {
        let item = |title: &str, episode: &str, watched_at| Watched {
            title: title.into(),
            episode: episode.into(),
            watched_at,
        };
        let works = group_watched(vec![
            item("A 第1期", "第2話", 300),
            item("A シーズン1", "第1話", 200),
            item("A 第1期", "第1話", 100),
            item("B", "後の話", 900),
            item("B", "先の話", 800),
            item("映画", "", 50),
        ]);
        let shown: Vec<_> = works
            .iter()
            .map(|work| {
                let viewings = work.viewings.iter();
                let viewings = viewings.map(|viewing| (viewing.episode, viewing.watched_at));
                (&*work.name, work.movie, viewings.collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("B", false, vec![(1, 800), (2, 900)]),
                ("A", false, vec![(1, 100), (2, 300)]),
                ("映画", true, vec![(1, 50)]),
            ]
        );
    }

    #[test]
    fn the_right_season_is_chosen() {
        let all = [
            found(10, "呪術廻戦", "TV", 24),
            found(11, "呪術廻戦 0", "映画", 1),
            found(12, "呪術廻戦PV", "配信", 3),
            found(20, "呪術廻戦 第2期", "TV", 23),
            found(30, "呪術廻戦 死滅回游 前編", "TV", 12),
        ];
        let matched = |title, episodes: &[u32]| {
            let matched = match_work(&work(title, episodes), &all).into_iter();
            let ids = matched.map(|one| (one.anime.anilist_id, one.viewings.len(), one.certain));
            ids.collect::<Vec<_>>()
        };
        assert_eq!(matched("呪術廻戦", &[1, 2]), [(10, 2, true)]);
        assert_eq!(matched("呪術廻戦 シーズン2", &[5]), [(20, 1, true)]);
        assert_eq!(matched("呪術廻戦 死滅回游 前編", &[1]), [(30, 1, true)]);
        assert_eq!(matched("呪術廻戦 シーズン3", &[1]), [(30, 1, false)]);
        assert_eq!(
            matched("呪術廻戦", &[1, 25]),
            [(10, 1, false)],
            "話数が合わない"
        );
        assert_eq!(matched("相棒", &[1]), []);
    }

    #[test]
    fn a_season_in_two_halves_is_divided() {
        let all = [
            found(20, "SPY×FAMILY 第2クール", "TV", 13),
            found(10, "SPY×FAMILY", "TV", 12),
            found(30, "SPY×FAMILY Season 2", "TV", 12),
        ];
        let matched = match_work(&work("SPY×FAMILY シーズン1", &[11, 12, 13, 25]), &all);
        let shown: Vec<_> = matched
            .iter()
            .map(|one| {
                let episodes = one.viewings.iter().map(|viewing| viewing.episode);
                (one.anime.anilist_id, episodes.collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(shown, [(10, vec![11, 12]), (20, vec![1, 13])]);
    }
}
