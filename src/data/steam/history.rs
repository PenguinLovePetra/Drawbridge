//! Steamが残している記録から、いつ遊んだかを読む。

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Local, NaiveDateTime, TimeZone as _};

use super::vdf::Vdf;
use crate::domain::Play;

/// 遊んでいる途中のもの。
struct Running {
    started_at: i64,
    /// 最後にプロセスが1つ終わった時刻。
    last_exit: Option<i64>,
}

/// `logs/gameprocess_log.txt` を読む。古い順に並んでいる。
///
/// ゲームのプロセスが現れると「AppID 10 adding PID …」、1つ終わるたびに「no longer tracking」、
/// 全部終わると「Remove 10 from running list」が、日時付きで書かれる。
pub fn parse_log(log: &str) -> Vec<Play> {
    let mut running: BTreeMap<u32, Running> = BTreeMap::new();
    let mut plays = Vec::new();
    for line in log.lines() {
        let Some((time, message)) = split_line(line) else {
            continue;
        };
        if message.starts_with("Client version") {
            // 前のSteamが、終わりを書かずに落ちていた。分かっている所までを残す。
            for (appid, game) in std::mem::take(&mut running) {
                plays.extend(game.last_exit.map(|ended_at| Play {
                    appid,
                    started_at: game.started_at,
                    ended_at,
                }));
            }
        } else if let Some(rest) = message.strip_prefix("Remove ") {
            let appid = first_number(rest);
            if let Some((appid, game)) = appid.and_then(|id| Some((id, running.remove(&id)?))) {
                plays.push(Play {
                    appid,
                    started_at: game.started_at,
                    ended_at: time,
                });
            }
        } else if let Some(rest) = message.strip_prefix("AppID ")
            && let Some(appid) = first_number(rest)
        {
            if rest.contains(" adding PID ") {
                running.entry(appid).or_insert(Running {
                    started_at: time,
                    last_exit: None,
                });
            } else if rest.contains(" no longer tracking PID ")
                && let Some(game) = running.get_mut(&appid)
            {
                game.last_exit = Some(time);
            }
        }
    }
    // 時計を戻したときなどの、おかしな記録は使わない。
    plays.retain(|play| play.ended_at > play.started_at);
    plays
}

/// 「[2026-08-16 19:22:35] 本文」を、時刻と本文に分ける。時刻はこのPCの時間帯。
fn split_line(line: &str) -> Option<(i64, &str)> {
    let (time, message) = line.strip_prefix('[')?.split_once("] ")?;
    let time = NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M:%S").ok()?;
    let time = Local.from_local_datetime(&time).earliest()?;
    Some((time.timestamp(), message))
}

fn first_number(text: &str) -> Option<u32> {
    text.split(' ').next()?.parse().ok()
}

/// 実績を解除した時刻。古い順。
pub fn achievement_times(stats: &Vdf) -> BTreeSet<i64> {
    let mut times = BTreeSet::new();
    let mut waiting = vec![stats];
    while let Some(node) = waiting.pop() {
        for (key, value) in node.entries() {
            if key.eq_ignore_ascii_case("AchievementTimes") {
                let found = value.entries().iter();
                times.extend(
                    found
                        .filter_map(|(_, time)| time.text()?.parse::<i64>().ok())
                        .filter(|&time| time > 0),
                );
            } else {
                waiting.push(value);
            }
        }
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        split_line(&format!("[2026-08-{text}] x")).unwrap().0
    }

    #[test]
    fn plays_are_read_from_the_log() {
        let log = "\u{feff}[2026-08-16 19:00:00] Client version: 1\r
[2026-08-16 20:00:00] AppID 10 adding PID 1 as a tracked process \"\"C:\\a.exe\"\"\r
[2026-08-16 20:00:05] AppID 10 adding PID 2 as a tracked process \"\"C:\\b.exe\"\"\r
[2026-08-16 20:10:00] AppID 20 adding PID 3 as a tracked process \"\"C:\\c.exe\"\"\r
[2026-08-16 20:30:00] AppID 10 no longer tracking PID 1, exit code 0\r
[2026-08-16 21:00:00] AppID 10 no longer tracking PID 2, exit code 0\r
[2026-08-16 21:00:01] Remove 10 from running list\r
[2026-08-16 21:00:02] Remove 99 from running list\r
\r
[2026-08-17 21:20:00] AppID 20 no longer tracking PID 3, exit code 0\r
[2026-08-17 22:00:00] AppID 30 adding PID 4 as a tracked process \"\"C:\\d.exe\"\"\r
[2026-08-18 09:00:00] Client version: 1\r
[2026-08-18 10:00:00] AppID 10 adding PID 5 as a tracked process \"\"C:\\a.exe\"\"\r
こわれた行";
        let play = |appid, start: &str, end: &str| Play {
            appid,
            started_at: at(start),
            ended_at: at(end),
        };
        assert_eq!(
            parse_log(log),
            [
                play(10, "16 20:00:00", "16 21:00:01"),
                // Steamが落ちたので、最後のプロセスが終わった時刻まで。
                play(20, "16 20:10:00", "17 21:20:00"),
                // appid 30は終わりが分からず、最後の10はまだ遊んでいる途中。
            ]
        );
    }

    #[test]
    fn achievement_times_are_found_wherever_they_are() {
        let stats = Vdf::parse(
            r#""cache" { "crc" "5" "3" { "data" "7" "AchievementTimes" { "0" "300" "4" "0" } }
                "9" { "AchievementTimes" { "1" "100" } } }"#,
        );
        assert_eq!(Vec::from_iter(achievement_times(&stats)), [100, 300]);
    }
}
