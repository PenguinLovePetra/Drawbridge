//! 時刻と時間の、読み書きの形。

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 時間を数字と単位に分ける。
pub fn duration_parts(seconds: i64) -> Vec<(i64, &'static str)> {
    let minutes = seconds.max(0) / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) if seconds > 0 => vec![(1, "分未満")],
        (0, m) => vec![(m, "分")],
        (h, 0) => vec![(h, "時間")],
        (h, m) => vec![(h, "時間"), (m, "分")],
    }
}

pub fn format_duration(seconds: i64) -> String {
    let parts = duration_parts(seconds).into_iter();
    parts
        .map(|(value, unit)| format!("{value}{unit}"))
        .collect()
}

/// 一覧のように狭い場所で使う、分を省いた形。
pub fn format_hours(seconds: i64) -> String {
    match seconds / 3600 {
        0 => format_duration(seconds),
        hours => format!("{hours}時間"),
    }
}

const DATE_TIME_FORMAT: &str = "%Y/%m/%d %H:%M";

pub fn format_date_time(timestamp: i64) -> String {
    format_local(timestamp, DATE_TIME_FORMAT)
}

pub fn format_date(timestamp: i64) -> String {
    format_local(timestamp, "%Y/%m/%d")
}

fn format_local(timestamp: i64, format: &str) -> String {
    match DateTime::from_timestamp(timestamp, 0) {
        Some(utc) => utc.with_timezone(&Local).format(format).to_string(),
        None => "-".into(),
    }
}

pub fn parse_date_time(text: &str) -> Option<i64> {
    let text = text.trim().replace('-', "/");
    let naive = NaiveDateTime::parse_from_str(&text, DATE_TIME_FORMAT).ok()?;
    Some(Local.from_local_datetime(&naive).earliest()?.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(0), "0分");
        assert_eq!(format_duration(59), "1分未満");
        assert_eq!(format_duration(3600), "1時間");
        assert_eq!(format_duration(3661 + 60), "1時間2分");
        assert_eq!(format_hours(3661 + 60), "1時間");
        assert_eq!(format_hours(1800), "30分");
    }

    #[test]
    fn date_time_round_trips() {
        let timestamp = parse_date_time("2026-01-02 03:04").unwrap();
        assert_eq!(format_date_time(timestamp), "2026/01/02 03:04");
        assert_eq!(parse_date_time("きのう"), None);
    }
}
