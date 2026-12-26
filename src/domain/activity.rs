//! いつ、どれだけ遊んだかを、日ごとにまとめたもの。

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike as _, Days, Local, NaiveDate};

/// 遊んだ長さの段階の数。0は、遊んでいない日。
pub const LEVELS: usize = 5;

/// このPCの時間帯での日付。日をまたいだプレイは、始めた日のものとする。
pub fn day_of(timestamp: i64) -> NaiveDate {
    DateTime::from_timestamp(timestamp, 0)
        .unwrap_or_default()
        .with_timezone(&Local)
        .date_naive()
}

/// その月の1日。
pub fn first_of(date: NaiveDate) -> NaiveDate {
    date - Days::new(u64::from(date.day0()))
}

/// 1日に遊んだ長さを、色の濃さの段階にする。
pub fn play_level(seconds: i64) -> usize {
    match seconds {
        ..=0 => 0,
        1..1_800 => 1,
        1_800..7_200 => 2,
        7_200..14_400 => 3,
        _ => LEVELS - 1,
    }
}

/// すべてのゲームの、日ごとの記録。
#[derive(Default)]
pub struct Activity(BTreeMap<NaiveDate, BTreeMap<i64, i64>>);

impl Activity {
    /// `plays` は、ゲームのid、始めた時刻、遊んだ秒数。
    pub fn new(plays: impl IntoIterator<Item = (i64, i64, i64)>) -> Activity {
        let mut days: BTreeMap<NaiveDate, BTreeMap<i64, i64>> = BTreeMap::new();
        for (game_id, started_at, seconds) in plays {
            if seconds > 0 {
                let day = days.entry(day_of(started_at)).or_default();
                *day.entry(game_id).or_default() += seconds;
            }
        }
        Activity(days)
    }

    /// 日ごとに遊んだ秒数。
    pub fn seconds_by_day(&self) -> BTreeMap<NaiveDate, i64> {
        let days = self.0.iter();
        days.map(|(&day, games)| (day, games.values().sum()))
            .collect()
    }

    /// その日に遊んだゲームのidと秒数。長く遊んだ順。
    pub fn games_on(&self, day: NaiveDate) -> Vec<(i64, i64)> {
        let mut games: Vec<(i64, i64)> = self
            .0
            .get(&day)
            .into_iter()
            .flatten()
            .map(|(&id, &seconds)| (id, seconds))
            .collect();
        games.sort_by_key(|&(id, seconds)| (-seconds, id));
        games
    }

    /// 記録のある年。新しい順。
    pub fn years(&self) -> Vec<i32> {
        let mut years: Vec<i32> = self.0.keys().map(|day| day.year()).collect();
        years.dedup();
        years.reverse();
        years
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::parse_date_time;

    #[test]
    fn plays_are_added_up_by_day_and_game() {
        let at = |text| parse_date_time(text).unwrap();
        let activity = Activity::new([
            (1, at("2025/12/31 23:50"), 1200),
            (1, at("2026/01/02 10:00"), 600),
            (2, at("2026/01/02 12:00"), 900),
            (1, at("2026/01/02 20:00"), 600),
            (3, at("2026/01/05 20:00"), 0),
        ]);
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let days: Vec<_> = activity.seconds_by_day().into_iter().collect();
        assert_eq!(
            days,
            [(date(2025, 12, 31), 1200), (date(2026, 1, 2), 2100)],
            "遊んでいない日は入らない"
        );
        assert_eq!(activity.games_on(date(2026, 1, 2)), [(1, 1200), (2, 900)]);
        assert_eq!(activity.games_on(date(2026, 1, 1)), []);
        assert_eq!(activity.years(), [2026, 2025]);
    }

    #[test]
    fn longer_plays_have_higher_levels() {
        let levels = [0, 60, 1_800, 7_200, 14_400, 80_000].map(play_level);
        assert_eq!(levels, [0, 1, 2, 3, 4, 4]);
        assert!(levels.iter().all(|&level| level < LEVELS));
    }
}
