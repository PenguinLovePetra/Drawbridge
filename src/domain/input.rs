//! 画面から受け取って保存する項目。

use std::path::PathBuf;

/// ゲームの追加と編集。
#[derive(Clone, Debug, Default)]
pub struct GameInput {
    pub title: String,
    pub exe_path: Option<PathBuf>,
    pub install_dir: Option<PathBuf>,
    pub launch_args: String,
}

/// 手で加えるプレイ記録。
#[derive(Clone, Debug, Default)]
pub struct SessionInput {
    pub started_at: i64,
    pub seconds: i64,
    pub memo: String,
}
