//! 画面からできること。状態を1か所に持ち、保存と検出を順序よく進める。

mod anime;
mod board;
mod check;
mod library;
mod riot;
mod tracker;

pub use anime::WORKS_AT_ONCE;
pub use board::{PictureSource, picture_sample};
pub use check::{GameField, Rejected, RiotField, SessionField};
pub use library::{Library, LibraryEvent};
