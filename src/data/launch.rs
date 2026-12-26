//! ゲームの起動。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{null, null_mut};

use anyhow::{Result, bail};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::riot;
use crate::domain::Game;

/// 終わるまで呼び出し元を止めるので、画面のスレッドでは呼ばない。
pub fn launch(game: &Game) -> Result<()> {
    if let Some(appid) = game.steam_appid {
        return shell_open(OsStr::new(&format!("steam://rungameid/{appid}")), "", None);
    }
    if let Some(title) = game.riot {
        let (client, args) = riot::client(title)?;
        return shell_open(client.as_os_str(), &args, client.parent());
    }
    let Some(exe) = &game.exe_path else {
        bail!("実行ファイルが設定されていません");
    };
    if !exe.is_file() {
        bail!("実行ファイルが見つかりません: {}", exe.display());
    }
    shell_open(exe.as_os_str(), &game.launch_args, exe.parent())
}

/// `std::process::Command` と違い、管理者権限が必要なexeでもUACの確認を出して起動できる。
fn shell_open(target: &OsStr, args: &str, dir: Option<&Path>) -> Result<()> {
    let target_wide = wide(target);
    let args = wide(OsStr::new(args));
    let dir = dir.map(|dir| wide(dir.as_os_str()));
    // SAFETY: 渡すポインタはすべて、呼び出しの間生きているNUL終端のUTF-16文字列かNULL。
    let code = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            target_wide.as_ptr(),
            args.as_ptr(),
            dir.as_ref().map_or(null(), |dir| dir.as_ptr()),
            SW_SHOWNORMAL,
        )
    } as isize;
    // 32以下がエラー、という16bit時代からの仕様。
    if code <= 32 {
        bail!(
            "{} を起動できませんでした (コード {code})",
            target.to_string_lossy()
        );
    }
    Ok(())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}
