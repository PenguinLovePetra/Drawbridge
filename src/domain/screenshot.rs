//! PCに残っているスクリーンショット。

use std::path::PathBuf;

use super::Session;

/// 遊び始める直前や、閉じた直後に撮ったものも、そのゲームのものとみなす。
const MARGIN: i64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    pub path: PathBuf,
    pub taken_at: i64,
}

/// `time` に、そのゲームを遊んでいたか。
pub fn was_playing(sessions: &[Session], time: i64) -> bool {
    sessions
        .iter()
        .any(|session| (session.started_at - MARGIN..=session.ended_at + MARGIN).contains(&time))
}
