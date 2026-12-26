//! 画面からできること。状態を1か所に持ち、保存と検出を順序よく進める。

mod check;
mod library;
mod tracker;

pub use check::{GameField, Rejected, SessionField};
pub use library::{Library, LibraryEvent};
