//! データの形と決まりごと。画面にも、保存のしかたにも、Windowsにも依存しない。

mod activity;
mod game;
mod input;
mod record;
mod settings;
mod steam;
mod time;

pub use activity::{Activity, LEVELS, day_of, first_of, play_level};
pub use game::{
    Achievements, Game, SortKey, Stars, Status, merge_order, search_key, visible_games,
};
pub use input::{GameInput, SessionInput};
pub use record::{MIN_SESSION, Memo, Session};
pub use settings::{ListView, Motion, Settings};
pub use steam::{Play, SteamChoice, SteamChoices, SteamGame, choices};
pub use time::{
    duration_parts, format_date, format_date_time, format_duration, format_hours, now,
    parse_date_time,
};
