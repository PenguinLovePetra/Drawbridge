//! Steamで見つけたゲームのうち、どれを一覧に加えるか。

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::Game;

/// 取り込むときの初期値。
#[derive(Clone, Debug)]
pub struct SteamGame {
    pub appid: u32,
    pub title: String,
    /// インストールしていなければ `None`。
    pub install_dir: Option<PathBuf>,
    pub cover: Option<PathBuf>,
    pub played_seconds: i64,
    pub last_played: Option<i64>,
}

/// 終わったプレイ1回分。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Play {
    pub appid: u32,
    pub started_at: i64,
    pub ended_at: i64,
}

/// 一覧に加えられるゲーム。
#[derive(Clone, Debug)]
pub struct SteamChoice {
    pub game: SteamGame,
    /// 加えるか。始めは、インストールしていて、前に外していないものだけ。
    pub chosen: bool,
    /// 前に一覧から外した。
    pub hidden: bool,
}

pub struct SteamChoices {
    pub games: Vec<SteamChoice>,
    /// 未インストールのゲームを調べられなかったとき。
    pub owned_error: Option<String>,
}

/// まだ一覧にないゲーム。自分で選ぶときも、自動で加えるときも、この決まりを使う。
pub fn choices(found: &[SteamGame], known: &[Game], hidden: &BTreeSet<u32>) -> Vec<SteamChoice> {
    let known: BTreeSet<u32> = known.iter().filter_map(|game| game.steam_appid).collect();
    found
        .iter()
        .filter(|game| !known.contains(&game.appid))
        .map(|game| {
            let hidden = hidden.contains(&game.appid);
            SteamChoice {
                game: game.clone(),
                chosen: game.install_dir.is_some() && !hidden,
                hidden,
            }
        })
        .collect()
}
