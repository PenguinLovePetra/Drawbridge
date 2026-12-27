//! データの形と決まりごと。画面にも、保存のしかたにも、Windowsにも依存しない。

mod activity;
mod anime;
mod board;
mod game;
mod input;
mod record;
mod riot;
mod screenshot;
mod settings;
mod steam;
mod time;
mod watch_history;

pub use activity::{Activity, LEVELS, day_of, first_of, play_level};
pub use anime::{Anime, FoundAnime, Viewing, WatchStatus, viewing_seconds, visible_anime};
pub use board::{
    Board, Paper, Picture, Pinned, Scrap, Spot, Yarn, link_in, site_of, spread, youtube_id,
};
pub use game::{
    Achievements, Game, SortKey, Stars, Status, merge_order, search_key, visible_games,
};
pub use input::{GameInput, SessionInput};
pub use record::{MIN_SESSION, Memo, Session, Subject};
pub use riot::{RiotId, RiotMatch, RiotTitle};
pub use screenshot::{Screenshot, Span, is_during, play_times, viewing_times};
pub use settings::{ListView, Motion, Settings};
pub use steam::{Play, SteamChoice, SteamChoices, SteamGame, choices};
pub use time::{
    duration_parts, format_date, format_date_time, format_duration, format_hours, now,
    parse_date_time,
};
pub use watch_history::{
    MatchedAnime, Watched, WatchedWork, group_watched, match_work, split_title,
};
