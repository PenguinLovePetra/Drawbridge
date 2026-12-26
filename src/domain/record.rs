//! 遊んだ記録と、メモ。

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

/// メモを付ける相手。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Game(i64),
    Anime(i64),
}

#[derive(Clone, Debug)]
pub struct Memo {
    pub id: i64,
    pub created_at: i64,
    pub text: String,
}
