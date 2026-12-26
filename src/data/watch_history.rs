//! 配信サービスから書き出した視聴履歴のファイル。CSVかJSONで、列の名前はサービスごとに違う。

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone as _, Utc};
use serde_json::Value;

use crate::domain::{Watched, WatchedWork, group_watched, now, split_title};

/// 視聴履歴は、何年分でもこれよりずっと小さい。
const MAX_SIZE: u64 = 64 * 1024 * 1024;

pub fn read(path: &Path) -> Result<Vec<WatchedWork>> {
    let size = std::fs::metadata(path).context("ファイルを読めません")?;
    ensure!(size.len() <= MAX_SIZE, "ファイルが大きすぎます");
    let bytes = std::fs::read(path).context("ファイルを読めません")?;
    read_text(&String::from_utf8_lossy(&bytes))
}

fn read_text(text: &str) -> Result<Vec<WatchedWork>> {
    let text = text.trim_start_matches('\u{feff}').trim();
    let table = match text.starts_with(['[', '{']) {
        true => json_table(text)?,
        false => csv_table(text),
    };
    let watched = read_table(&table)?;
    ensure!(!watched.is_empty(), "視聴履歴が入っていません");
    Ok(group_watched(watched))
}

/// 1行目が列の名前。
type Table = Vec<Vec<String>>;

fn json_table(text: &str) -> Result<Table> {
    let value: Value = serde_json::from_str(text).context("JSONとして読めません")?;
    let items = match value {
        Value::Array(items) => items,
        Value::Object(fields) => {
            let mut lists = fields.into_iter().filter_map(|(_, value)| match value {
                Value::Array(items) => Some(items),
                _ => None,
            });
            lists.next().unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let mut names: Vec<String> = Vec::new();
    for item in items.iter().filter_map(Value::as_object) {
        for name in item.keys() {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
    }
    let rows = items.iter().map(|item| {
        let cells = names.iter().map(|name| match item.get(name) {
            Some(Value::String(text)) => text.clone(),
            None | Some(Value::Null) => String::new(),
            Some(value) => value.to_string(),
        });
        cells.collect()
    });
    let rows: Table = rows.collect();
    Ok(std::iter::once(names).chain(rows).collect())
}

fn csv_table(text: &str) -> Table {
    let mut table = Table::new();
    let (mut row, mut cell) = (Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                table.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    row.push(cell);
    table.push(row);
    table
}

fn read_table(table: &Table) -> Result<Vec<Watched>> {
    let Some((names, rows)) = table.split_first() else {
        bail!("視聴履歴が入っていません");
    };
    let names: Vec<String> = names
        .iter()
        .map(|name| name.trim().to_lowercase().replace([' ', '_', '-'], ""))
        .collect();
    let column = |fits: &dyn Fn(&str) -> bool| names.iter().position(|name| fits(name));
    let title = column(&|name| matches!(name, "title" | "タイトル" | "作品名"))
        .or_else(|| column(&|name| name.contains("title") && !name.contains("episode")));
    let date = ["date", "日付", "日時", "timestamp", "time"]
        .iter()
        .find_map(|&word| column(&|name| name.contains(word)));
    let (Some(title), Some(date)) = (title, date) else {
        bail!("視聴履歴として読めません。日付とタイトルの列があるファイルを選んでください");
    };
    let episode = column(&|name| matches!(name, "episodetitle" | "episodename" | "エピソード"));
    let cell = |row: &[String], ix: usize| row.get(ix).map_or("", |cell| cell.trim()).to_owned();

    let dates: Vec<String> = rows.iter().map(|row| cell(row, date)).collect();
    let times = read_times(&dates);
    ensure!(
        times.iter().any(Option::is_some),
        "日付の形が分かりません（{}）",
        dates
            .iter()
            .find(|date| !date.is_empty())
            .map_or("空", |date| date)
    );
    // 話の列がないファイルでは、「作品: 話」の形から分ける。
    let mut repeats: HashMap<String, usize> = HashMap::new();
    if episode.is_none() {
        for row in rows {
            let full = cell(row, title);
            for (at, _) in full.match_indices(": ") {
                *repeats.entry(full[..at].to_owned()).or_default() += 1;
            }
        }
    }
    let watched = rows.iter().zip(times).filter_map(|(row, time)| {
        let full = cell(row, title);
        let (title, episode) = match episode {
            Some(episode) => (full, cell(row, episode)),
            None => split_title(&full, |before| {
                repeats.get(before).is_some_and(|&count| count > 1)
            }),
        };
        (!title.is_empty()).then_some(Watched {
            title,
            episode,
            watched_at: time?,
        })
    });
    Ok(watched.collect())
}

/// 日付だけの形。国によって順が違うので、すべての行に合うものを選ぶ。
const DATES: [&str; 11] = [
    "%Y-%m-%d",
    "%Y/%m/%d",
    "%Y年%m月%d日",
    "%Y. %m. %d.",
    "%m/%d/%y",
    "%y/%m/%d",
    "%d/%m/%y",
    "%m/%d/%Y",
    "%d/%m/%Y",
    "%d.%m.%y",
    "%d.%m.%Y",
];

fn read_times(texts: &[String]) -> Vec<Option<i64>> {
    // 配信の視聴履歴に、これより前のものはない。
    let oldest = DateTime::<Utc>::UNIX_EPOCH.timestamp() + 30 * 365 * 24 * 3600;
    let newest = now() + 24 * 3600;
    let sane = |time: &i64| (oldest..=newest).contains(time);
    let written = |text: &String| !text.is_empty();

    let exact: Vec<_> = texts
        .iter()
        .map(|text| read_time(text).filter(sane))
        .collect();
    if exact.iter().any(Option::is_some) {
        return exact;
    }
    let mut best: (usize, Vec<Option<i64>>) = (0, vec![None; texts.len()]);
    let total = texts.iter().filter(|text| written(text)).count();
    for format in DATES {
        let times: Vec<_> = texts
            .iter()
            .map(|text| {
                let day = NaiveDate::parse_from_str(text, format).ok()?;
                // 時刻は分からないので、日付がずれない昼にする。
                let noon = day.and_time(NaiveTime::from_hms_opt(12, 0, 0)?);
                Some(Local.from_local_datetime(&noon).earliest()?.timestamp()).filter(sane)
            })
            .collect();
        let read: Vec<i64> = times.iter().copied().flatten().collect();
        // 月と日を取り違えると、新しい順に並ばない。
        let ordered = read.is_sorted() || read.iter().rev().is_sorted();
        let score = read.len() * 2 + usize::from(ordered && read.len() == total);
        if score > best.0 {
            best = (score, times);
        }
    }
    best.1
}

/// 時刻まで書いてあるもの。時差が書いてなければ、協定世界時とみなす。
fn read_time(text: &str) -> Option<i64> {
    if let Ok(number) = text.parse::<i64>() {
        return Some(if number > 100_000_000_000 {
            number / 1000
        } else {
            number
        });
    }
    if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        return Some(time.timestamp());
    }
    let text = text.trim_end_matches("UTC").trim_end_matches('Z').trim();
    let formats = [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y/%m/%d %H:%M:%S",
    ];
    let mut times = formats
        .iter()
        .filter_map(|format| NaiveDateTime::parse_from_str(text, format).ok());
    times.next().map(|time| time.and_utc().timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        read_time(text).unwrap()
    }

    #[test]
    fn prime_video_exports_are_read() {
        let csv = "\u{feff}\"Date Watched\",\"Type\",\"Title\",\"Episode Title\",\"Global Title Identifier\",\"Episode Global Title Identifier\",\"Path\",\"Episode Path\",\"Image URL\"\n\
            \"2025-09-28 02:00:24.173\",\"Series\",\"葬送のフリーレン 第2期\",\"第2話 \"\"旅\"\", 続き\",\"a\",\"b\",\"/x\",\"/y\",\"u\"\n\
            \"2025-09-27 02:00:24.173\",\"Series\",\"葬送のフリーレン 第2期\",\"第1話 旅\",\"a\",\"b\",\"/x\",\"/y\",\"u\"\n\
            \"2025-09-20 02:00:24.173\",\"Movie\",\"映画\",\"\",\"a\",\"\",\"/x\",\"\",\"u\"\n";
        let works = read_text(csv).unwrap();
        assert_eq!(works.len(), 2);
        assert_eq!(
            (&*works[0].name, works[0].season),
            ("葬送のフリーレン", Some(2))
        );
        let first = works[0].viewings[0];
        assert_eq!(
            (first.episode, first.watched_at),
            (1, at("2025-09-27T02:00:24Z"))
        );
        assert_eq!(works[0].viewings.len(), 2);
        assert!(works[1].movie);

        let json = r#"[{"dateWatched": 1759024824173, "type": "Series",
            "title": "葬送のフリーレン 第2期", "episodeTitle": "第2話", "id": "a"}]"#;
        let works = read_text(json).unwrap();
        assert_eq!(works[0].viewings[0].watched_at, at("2025-09-28 02:00:24"));
    }

    #[test]
    fn netflix_exports_are_read() {
        let day = |text: &str| {
            let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap();
            let noon = day.and_hms_opt(12, 0, 0).unwrap();
            Local.from_local_datetime(&noon).unwrap().timestamp()
        };
        let csv = "Title,Date\n\
            \"ダンジョン飯: シーズン1: 水炊き\",\"3/2/24\"\n\
            \"ダンジョン飯: シーズン1: ローストバジリスク\",\"2/28/24\"\n\
            \"映画の名前\",\"2/27/24\"\n";
        let works = read_text(csv).unwrap();
        assert_eq!(&*works[0].name, "ダンジョン飯");
        let times: Vec<i64> = works[0].viewings.iter().map(|one| one.watched_at).collect();
        assert_eq!(times, [day("2024-02-28"), day("2024-03-02")]);
        assert!(works[1].movie);
        // どちらとも読める日付は、新しい順に並ぶ読み方を選ぶ。
        let read = |dates: [&str; 3]| read_times(&dates.map(str::to_owned));
        assert_eq!(
            read(["01/02/24", "05/01/24", "04/01/24"])[0],
            Some(day("2024-02-01"))
        );
        assert_eq!(read(["24/3/2", "", "24/2/28"])[2], Some(day("2024-02-28")));
    }

    #[test]
    fn other_files_are_refused() {
        assert!(read_text("名前,数\nA,1").is_err());
        assert!(read_text("Title,Date\nA,いつか").is_err());
        assert!(read_text("").is_err());
        assert!(read_text("[1, 2]").is_err());
    }
}
