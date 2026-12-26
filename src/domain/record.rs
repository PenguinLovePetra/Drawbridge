//! 遊んだ記録と、進捗のメモ。

/// これより短いプレイは、起動に失敗しただけのことが多いので残さない。
pub const MIN_SESSION: i64 = 60;

#[derive(Clone, Debug)]
pub struct Session {
    pub id: i64,
    pub started_at: i64,
    pub ended_at: i64,
    pub seconds: i64,
    pub manual: bool,
    /// Steamの記録から取り込んだもの。
    pub from_steam: bool,
    pub memo: String,
}

#[derive(Clone, Debug)]
pub struct ProgressLog {
    pub id: i64,
    pub created_at: i64,
    pub progress: u8,
    pub text: String,
}
