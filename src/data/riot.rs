//! Riot Games。対戦の記録はRiot APIから、ゲームの場所はこのPCのRiot Clientの設定から読む。

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::http;
use crate::domain::{RiotId, RiotMatch, RiotTitle};

/// 日本と韓国のアカウントの記録がある所。
const HOST: &str = "https://asia.api.riotgames.com";
/// 1回に受け取れる、対戦の番号の数。
pub const PAGE: usize = 100;

/// 取り込めなかった理由。
pub enum Failure {
    /// 回数の上限に達した。この時間だけ待てば、続けられる。
    Busy(Duration),
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Failure {
        Failure::Failed(error)
    }
}

/// 1つのアカウントの記録。
#[derive(Clone)]
pub struct Account {
    key: String,
    puuid: String,
}

/// `None` は、見つからなかったとき。
fn get<T: DeserializeOwned>(path: &str, key: &str) -> Result<Option<T>, Failure> {
    let reply = http::get(&format!("{HOST}{path}"), &[("X-Riot-Token", key)])
        .context("Riot Gamesの記録")?;
    match reply.status {
        200 => Ok(Some(reply.json()?)),
        404 => Ok(None),
        429 => {
            // 待つ時間が書かれていないのは、Riot側が混んでいるとき。
            let wait = reply.retry_after.unwrap_or(Duration::from_secs(10));
            Err(Failure::Busy(wait))
        }
        401 | 403 => Err(Failure::Failed(anyhow!(
            "Riot APIキーが使えません。開発用のキーは24時間で切れるので、新しいキーを入れてください"
        ))),
        status => Err(Failure::Failed(anyhow!(
            "Riot Gamesの記録を読めません（{status}）"
        ))),
    }
}

impl Account {
    pub fn find(id: &RiotId, key: &str) -> Result<Account, Failure> {
        #[derive(Deserialize)]
        struct Found {
            puuid: String,
        }
        let (name, tag) = (http::encode(&id.name), http::encode(&id.tag));
        let path = format!("/riot/account/v1/accounts/by-riot-id/{name}/{tag}");
        let found: Option<Found> = get(&path, key)?;
        let found = found.with_context(|| format!("{}#{} が見つかりません", id.name, id.tag))?;
        Ok(Account {
            key: key.to_owned(),
            puuid: found.puuid,
        })
    }

    /// 対戦の番号。新しい順で、`start` 番目から。
    pub fn match_ids(&self, title: RiotTitle, start: usize) -> Result<Vec<String>, Failure> {
        let base = base(title);
        let puuid = &self.puuid;
        let path = format!("{base}/by-puuid/{puuid}/ids?start={start}&count={PAGE}");
        Ok(get(&path, &self.key)?.unwrap_or_default())
    }

    /// 記録が残っていない対戦は `None`。
    pub fn find_match(&self, title: RiotTitle, id: &str) -> Result<Option<RiotMatch>, Failure> {
        let path = format!("{}/{}", base(title), http::encode(id));
        let found: Option<Value> = get(&path, &self.key)?;
        Ok(found.and_then(|json| read_match(title, id, &self.puuid, &json)))
    }
}

fn base(title: RiotTitle) -> &'static str {
    match title {
        RiotTitle::League => "/lol/match/v5/matches",
        RiotTitle::Tft => "/tft/match/v1/matches",
    }
}

fn read_match(title: RiotTitle, id: &str, puuid: &str, json: &Value) -> Option<RiotMatch> {
    let info = json.get("info")?;
    let players = info.get("participants")?.as_array()?;
    let me = players
        .iter()
        .find(|player| player.get("puuid").and_then(Value::as_str) == Some(puuid))?;
    let number = |json: &Value, key: &str| json.get(key).and_then(Value::as_i64);
    let text = |json: &Value, key: &str| Some(json.get(key)?.as_str()?.to_owned());
    let (started_at, seconds, result) = match title {
        RiotTitle::League => {
            let length = number(info, "gameDuration")?;
            // パッチ11.20より前は、終わりの時刻がなく、長さがミリ秒で入っている。
            let seconds = match info.get("gameEndTimestamp") {
                Some(_) => length,
                None => length / 1000,
            };
            let champion = text(me, "championName")?;
            let score = ["kills", "deaths", "assists"]
                .map(|key| number(me, key).unwrap_or_default().to_string())
                .join("/");
            let outcome = match me.get("win")?.as_bool()? {
                true => "勝利",
                false => "敗北",
            };
            (
                number(info, "gameStartTimestamp")? / 1000,
                seconds,
                format!("{outcome} {champion} {score}"),
            )
        }
        RiotTitle::Tft => {
            let whole = info.get("game_length")?.as_f64()? as i64;
            // 脱落した後は遊んでいないので、そこまでの長さにする。
            let played = me.get("time_eliminated").and_then(Value::as_f64);
            let seconds = played.map_or(whole, |played| played as i64).min(whole);
            // 時刻は、対戦が終わったとき。
            let ended_at = number(info, "game_datetime")? / 1000;
            (
                started_from(info, ended_at, whole),
                seconds,
                format!("{}位", number(me, "placement")?),
            )
        }
    };
    (started_at > 0 && seconds > 0).then(|| RiotMatch {
        id: id.to_owned(),
        started_at,
        seconds,
        result,
    })
}

/// `gameCreation` があれば始まりが分かる。なければ、終わりから逆算する。
fn started_from(info: &Value, ended_at: i64, length: i64) -> i64 {
    let created = info.get("gameCreation").and_then(Value::as_i64);
    match created.map(|created| created / 1000) {
        Some(created) if created > 0 => created,
        _ => ended_at - length,
    }
}

/// ロゴの入った、縦長の公式の絵。Epic Gamesのストアが、カバーと近い形のものを持っている。
/// 読めなくなっていたら、Riot Gamesが配っているチャンピオンの絵にする。
pub fn cover(title: RiotTitle) -> Result<Vec<u8>> {
    let (product, champion) = match title {
        RiotTitle::League => ("league-of-legends", "Ahri"),
        RiotTitle::Tft => ("teamfight-tactics", "Jinx"),
    };
    let store =
        format!("https://store-content-ipv4.ak.epicgames.com/api/en-US/content/products/{product}");
    let art = http::get(&store, &[]).and_then(|reply| http::image(&portrait(&reply.json()?)?));
    art.or_else(|_| {
        http::image(&format!(
            "https://ddragon.leagueoflegends.com/cdn/img/champion/loading/{champion}_0.jpg"
        ))
    })
}

fn portrait(product: &Value) -> Result<String> {
    let pages = product.get("pages").and_then(Value::as_array);
    let mut pages = pages.into_iter().flatten();
    let url = pages.find_map(|page| {
        let url = page.pointer("/data/hero/portraitBackgroundImageUrl")?;
        url.as_str().filter(|url| !url.is_empty())
    });
    Ok(url.context("縦長の絵がありません")?.to_owned())
}

// ---- このPCのRiot Client ----

#[derive(Deserialize)]
struct Installs {
    /// ゲームのフォルダと、それを起動するRiot Client。
    #[serde(default)]
    associated_client: std::collections::HashMap<PathBuf, PathBuf>,
    rc_default: Option<PathBuf>,
}

fn installs() -> Result<Installs> {
    let data = std::env::var_os("ProgramData").context("ProgramData が設定されていません")?;
    let path = Path::new(&data).join("Riot Games/RiotClientInstalls.json");
    let bytes = std::fs::read(path).context("Riot Clientが見つかりません")?;
    serde_json::from_slice(&bytes).context("Riot Clientの設定を読めません")
}

/// インストールしてあれば、そのフォルダ。
pub fn install_dir(title: RiotTitle) -> Option<PathBuf> {
    let name = title.name();
    let mut dirs: Vec<PathBuf> = installs().ok()?.associated_client.into_keys().collect();
    dirs.retain(|dir| {
        let mut parts = dir.iter();
        // テスト用の版 (PBE) は、別のゲームとして扱う。
        parts.any(|part| part == name) && !dir.iter().any(|part| part == "PBE") && dir.is_dir()
    });
    // 末尾の区切りを落とし、Windowsの書き方に揃える。
    let dir = dirs.pop()?;
    Some(dir.components().collect())
}

/// Riot Clientと、そのゲームを始めるための引数。
pub fn client(title: RiotTitle) -> Result<(PathBuf, String)> {
    let product = match title {
        RiotTitle::League => "league_of_legends",
        RiotTitle::Tft => "teamfighttactics",
    };
    let client = installs()?.rc_default.filter(|client| client.is_file());
    let Some(client) = client else {
        bail!("Riot Clientが見つかりません");
    };
    let args = format!("--launch-product={product} --launch-patchline=live");
    Ok((client, args))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_league_match_is_read() {
        let mut json = json!({"info": {
            "gameStartTimestamp": 1_700_000_000_500_i64, "gameDuration": 1800, "gameEndTimestamp": 1,
            "participants": [
                {"puuid": "other", "championName": "Garen", "win": false},
                {"puuid": "me", "championName": "Ahri", "win": true, "kills": 8, "deaths": 2, "assists": 11},
            ],
        }});
        let read = |json: &Value| read_match(RiotTitle::League, "JP1_1", "me", json);
        let found = read(&json).unwrap();
        assert_eq!((found.started_at, found.seconds), (1_700_000_000, 1800));
        assert_eq!(found.result, "勝利 Ahri 8/2/11");
        json["info"]
            .as_object_mut()
            .unwrap()
            .remove("gameEndTimestamp");
        json["info"]["gameDuration"] = json!(1_800_000);
        assert_eq!(read(&json).unwrap().seconds, 1800, "昔の記録はミリ秒");
        assert_eq!(
            read_match(RiotTitle::League, "JP1_1", "nobody", &json),
            None
        );
    }

    #[test]
    fn the_portrait_is_found_in_a_store_page() {
        let art = json!({"hero": {"portraitBackgroundImageUrl": "https://example.com/a.png"}});
        let found = portrait(&json!({"pages": [{"data": {}}, {"data": art}]})).unwrap();
        assert_eq!(found, "https://example.com/a.png");
        assert!(portrait(&json!({"errorCode": "not_found"})).is_err());
    }

    /// 本物のストアが、今も読めるか。`cargo test -- --ignored` のときだけ通信する。
    #[test]
    #[ignore = "通信する"]
    fn covers_are_really_there() {
        for title in RiotTitle::ALL {
            let cover = image::load_from_memory(&cover(title).unwrap()).unwrap();
            assert!(cover.height() > cover.width(), "{}", title.name());
        }
    }

    #[test]
    fn a_tft_match_ends_when_the_player_is_out() {
        let json = json!({"info": {
            "game_datetime": 1_700_002_000_000_i64, "game_length": 2000.5,
            "participants": [{
                "puuid": "me", "placement": 3, "time_eliminated": 1500.2,
            }],
        }});
        let found = read_match(RiotTitle::Tft, "JP1_2", "me", &json).unwrap();
        assert_eq!((found.started_at, found.seconds), (1_700_000_000, 1500));
        assert_eq!(found.result, "3位");
    }
}
