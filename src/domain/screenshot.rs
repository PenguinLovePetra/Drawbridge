//! PCに残っているスクリーンショット。

use std::path::PathBuf;

use chrono::{DateTime, Local, NaiveTime};

use super::{Session, Viewing};

/// 遊び始める直前や、閉じた直後に撮ったものも、そのゲームのものとみなす。
const MARGIN: i64 = 60;
/// アニメは、見終わったときの時刻だけが残る。止めながら見ることもあるので、前を長めに取る。
const BEFORE_VIEWING: i64 = 2 * 60 * 60;
const AFTER_VIEWING: i64 = 30 * 60;
const HALF_DAY: i64 = 12 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    pub path: PathBuf,
    pub taken_at: i64,
}

/// 始まりと終わり。
pub type Span = (i64, i64);

pub fn play_times(sessions: Vec<Session>) -> Vec<Span> {
    let span = |session: Session| (session.started_at - MARGIN, session.ended_at + MARGIN);
    sessions.into_iter().map(span).collect()
}

pub fn viewing_times(viewings: Vec<Viewing>) -> Vec<Span> {
    let span = |Viewing { watched_at, .. }| match is_whole_day(watched_at) {
        true => (watched_at - HALF_DAY, watched_at + HALF_DAY),
        false => (watched_at - BEFORE_VIEWING, watched_at + AFTER_VIEWING),
    };
    viewings.into_iter().map(span).collect()
}

/// 日付しかない履歴は、その日の正午として取り込んである。
fn is_whole_day(time: i64) -> bool {
    let noon = NaiveTime::from_hms_opt(12, 0, 0);
    let time = DateTime::from_timestamp(time, 0);
    time.is_some_and(|time| Some(time.with_timezone(&Local).time()) == noon)
}

/// `time` が、どれかの間に入るか。
pub fn is_during(spans: &[Span], time: i64) -> bool {
    spans.iter().any(|&(from, to)| (from..=to).contains(&time))
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone as _};

    use super::*;

    #[test]
    fn a_viewing_with_only_a_date_covers_that_day() {
        let at = |hour, minute| {
            let day = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
            let time = day.and_hms_opt(hour, minute, 0).unwrap();
            Local.from_local_datetime(&time).unwrap().timestamp()
        };
        let spans = |watched_at| {
            viewing_times(vec![Viewing {
                episode: 1,
                watched_at,
            }])
        };
        assert!(is_during(&spans(at(12, 0)), at(23, 30)));
        let evening = spans(at(21, 10));
        assert!(is_during(&evening, at(20, 50)) && !is_during(&evening, at(12, 0)));
    }
}
