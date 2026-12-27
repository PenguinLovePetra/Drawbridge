//! 持っているSteamゲームを、Steamがローカルに置いているファイルから読む。
//! 通信はせず、Steam側のファイルも変更しない。

mod achievements;
mod history;
mod vdf;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::domain::{Achievements, Play, SteamGame};
use vdf::Vdf;

/// Steamworks共通ランタイム。ゲームではないが必ずマニフェストがある。
const REDISTRIBUTABLES: u32 = 228980;

pub struct SteamLibrary {
    pub games: Vec<SteamGame>,
    /// 未インストールのゲームを調べられなかったとき。Steamが形式を変えると起こりうる。
    pub owned_error: Option<String>,
}

struct Steam {
    dir: PathBuf,
    /// Steamの表示言語。ゲームの名前とカバー画像を合わせる。
    language: String,
}

/// 持っているゲームすべて。インストール済みのものは `install_dir` が入る。
pub fn library() -> Result<SteamLibrary> {
    Steam::find()?.library()
}

/// インストール済みのアプリと、そのフォルダ。
pub fn install_dirs() -> Result<HashMap<u32, PathBuf>> {
    let installed = Steam::find()?.installed()?;
    Ok(installed
        .into_iter()
        .map(|app| (app.appid, app.dir))
        .collect())
}

/// 持っているゲームの、これまでの時間と、いつ遊んだかと、実績の数。
#[derive(Default)]
pub struct Record {
    pub playtimes: HashMap<u32, Playtime>,
    pub plays: Vec<Play>,
    pub achievements: HashMap<u32, Achievements>,
}

pub fn record() -> Result<Record> {
    let steam = Steam::find()?;
    Ok(Record {
        playtimes: steam.playtimes(),
        plays: steam.plays(),
        achievements: steam.achievements(),
    })
}

/// 実績を解除した時刻。古い順。
pub fn achievement_times(appid: u32) -> Result<BTreeSet<i64>> {
    Ok(Steam::find()?.achievement_times(appid))
}

/// Steamのスクリーンショットが入るフォルダ。使っている人の数だけある。
pub fn screenshot_dirs(appid: u32) -> Vec<PathBuf> {
    let Ok(steam) = Steam::find() else {
        return Vec::new();
    };
    let users = std::fs::read_dir(steam.dir.join("userdata"));
    let users = users.into_iter().flatten().flatten();
    let shots = format!("760/remote/{appid}/screenshots");
    users.map(|user| user.path().join(&shots)).collect()
}

struct Installed {
    appid: u32,
    name: String,
    dir: PathBuf,
}

impl Steam {
    fn find() -> Result<Steam> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
            .context("Steamが見つかりません")?;
        let dir: String = key
            .get_value("SteamPath")
            .context("Steamが見つかりません")?;
        Ok(Steam {
            dir: dir.into(),
            language: key
                .get_value("Language")
                .unwrap_or_else(|_| "english".into()),
        })
    }

    fn library(&self) -> Result<SteamLibrary> {
        let playtimes = self.playtimes();
        let owned = self.owned(&playtimes);
        let owned_error = owned.as_ref().err().map(|error| format!("{error:#}"));
        let mut titles = owned.unwrap_or_default();
        let mut dirs = HashMap::new();
        for app in self.installed()? {
            titles.entry(app.appid).or_insert(app.name);
            dirs.insert(app.appid, app.dir);
        }
        let mut games: Vec<SteamGame> = titles
            .into_iter()
            .map(|(appid, title)| {
                let playtime = playtimes.get(&appid);
                SteamGame {
                    appid,
                    title,
                    install_dir: dirs.remove(&appid),
                    cover: self.cover(appid),
                    played_seconds: playtime.map_or(0, |playtime| playtime.minutes * 60),
                    last_played: playtime.and_then(|playtime| playtime.last_played),
                }
            })
            .collect();
        games.sort_by_key(|game| (game.install_dir.is_none(), game.title.to_lowercase()));
        Ok(SteamLibrary { games, owned_error })
    }

    fn installed(&self) -> Result<Vec<Installed>> {
        let folders = Vdf::read(&self.dir.join("steamapps/libraryfolders.vdf"))?;
        let mut apps: Vec<Installed> = Vec::new();
        for library in folders
            .get("libraryfolders")
            .into_iter()
            .flat_map(Vdf::entries)
            .filter_map(|(_, folder)| folder.get("path")?.text())
        {
            let steamapps = Path::new(library).join("steamapps");
            // 取り外したドライブなど、読めないライブラリは飛ばす。
            let Ok(files) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().to_lowercase();
                if name.starts_with("appmanifest_")
                    && name.ends_with(".acf")
                    && let Ok(manifest) = Vdf::read(&file.path())
                    && let Some(app) = read_manifest(&manifest, &steamapps)
                    && !apps.iter().any(|known| known.appid == app.appid)
                {
                    apps.push(app);
                }
            }
        }
        Ok(apps)
    }

    /// 持っているゲームのappidと名前。DLCやサウンドトラックは含まない。
    fn owned(&self, playtimes: &HashMap<u32, Playtime>) -> Result<HashMap<u32, String>> {
        let packages = vdf::read(&self.dir.join("appcache/packageinfo.vdf"))?;
        let mut owned = HashSet::new();
        for (id, package) in vdf::parse_packageinfo(&packages)? {
            let apps = package
                .get(&id.to_string())
                .and_then(|package| package.get("appids"));
            owned.extend(
                apps.into_iter()
                    .flat_map(Vdf::entries)
                    .filter_map(|(_, appid)| appid.text()?.parse::<u32>().ok())
                    // パッケージ0は全員が持つ無料アプリの束なので、遊んだものだけを数える。
                    .filter(|appid| id != 0 || playtimes.contains_key(appid)),
            );
        }
        let dir = self.dir.join("appcache/appinfo");
        let files =
            std::fs::read_dir(&dir).with_context(|| format!("{} を読めません", dir.display()))?;
        let mut games = HashMap::new();
        for file in files.flatten() {
            for (appid, info) in vdf::parse_appinfo(&vdf::read(&file.path())?)? {
                if owned.contains(&appid)
                    && let Some(title) = self.game_title(&info)
                {
                    games.insert(appid, title);
                }
            }
        }
        Ok(games)
    }

    fn game_title(&self, info: &Vdf) -> Option<String> {
        let common = info.get("appinfo")?.get("common")?;
        if !common.get("type")?.text()?.eq_ignore_ascii_case("game") {
            return None;
        }
        let localized = common
            .get("name_localized")
            .and_then(|names| names.get(&self.language))
            .and_then(Vdf::text)
            .filter(|name| !name.is_empty());
        Some(localized.or_else(|| common.get("name")?.text())?.to_owned())
    }

    /// 縦長の画像を優先する。新しい形式ではハッシュ名のサブフォルダに入っている。
    fn cover(&self, appid: u32) -> Option<PathBuf> {
        let dir = self
            .dir
            .join("appcache/librarycache")
            .join(appid.to_string());
        let mut dirs = vec![dir.clone()];
        dirs.extend(
            std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir()),
        );
        [
            "library_600x900",
            "library_capsule",
            "library_header",
            "header",
        ]
        .iter()
        .flat_map(|name| {
            [
                format!("{name}_{}.jpg", self.language),
                format!("{name}.jpg"),
            ]
        })
        .find_map(|name| {
            dirs.iter()
                .map(|dir| dir.join(&name))
                .find(|path| path.is_file())
        })
    }

    /// Steamが残しているのは直近の数か月分だけ。記録がなくても、エラーにはしない。
    fn plays(&self) -> Vec<Play> {
        // 大きくなると、Steamは古い方を別の名前にして、新しいファイルに書き始める。
        let log = ["gameprocess_log.previous.txt", "gameprocess_log.txt"].map(|name| {
            let bytes = std::fs::read(self.dir.join("logs").join(name)).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        });
        history::parse_log(&log.join("\n"))
    }

    /// 複数アカウントがあるPCでは、いちばん多く解除している数を使う。
    fn achievements(&self) -> HashMap<u32, Achievements> {
        let mut result: HashMap<u32, Achievements> = HashMap::new();
        let users = std::fs::read_dir(self.dir.join("userdata"));
        for user in users.into_iter().flatten().flatten() {
            let cache = user.path().join("config/librarycache");
            for (appid, found) in achievements::read_folder(&cache) {
                let best = result.entry(appid).or_insert(found);
                if best.unlocked < found.unlocked {
                    *best = found;
                }
            }
        }
        result
    }

    fn achievement_times(&self, appid: u32) -> BTreeSet<i64> {
        let end = format!("_{appid}.bin");
        let files = std::fs::read_dir(self.dir.join("appcache/stats"));
        files
            .into_iter()
            .flatten()
            .flatten()
            .filter(|file| {
                let name = file.file_name().to_string_lossy().into_owned();
                name.starts_with("UserGameStats_") && name.ends_with(&end)
            })
            .filter_map(|file| vdf::parse_binary(&std::fs::read(file.path()).ok()?).ok())
            .flat_map(|stats| history::achievement_times(&stats))
            .collect()
    }

    /// 複数アカウントがあるPCでは、いちばん長く遊んでいる記録を使う。
    fn playtimes(&self) -> HashMap<u32, Playtime> {
        let mut result: HashMap<u32, Playtime> = HashMap::new();
        let users = std::fs::read_dir(self.dir.join("userdata"));
        for user in users.into_iter().flatten().flatten() {
            let Ok(config) = Vdf::read(&user.path().join("config/localconfig.vdf")) else {
                continue;
            };
            let apps = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]
                .iter()
                .try_fold(&config, |node, key| node.get(key));
            for (appid, app) in apps.into_iter().flat_map(Vdf::entries) {
                let (Ok(appid), Some(minutes)) = (appid.parse(), app.number("Playtime")) else {
                    continue;
                };
                if result.get(&appid).is_none_or(|best| best.minutes < minutes) {
                    let last_played = app.number("LastPlayed").filter(|&time| time > 0);
                    result.insert(
                        appid,
                        Playtime {
                            minutes,
                            last_played,
                        },
                    );
                }
            }
        }
        result
    }
}

fn read_manifest(manifest: &Vdf, steamapps: &Path) -> Option<Installed> {
    let state = manifest.get("AppState")?;
    let appid = state.number("appid")?.try_into().ok()?;
    if appid == REDISTRIBUTABLES {
        return None;
    }
    Some(Installed {
        appid,
        name: state.get("name")?.text()?.to_owned(),
        dir: steamapps
            .join("common")
            .join(state.get("installdir")?.text()?),
    })
}

pub struct Playtime {
    pub minutes: i64,
    pub last_played: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSteam(Steam);

    impl FakeSteam {
        fn new(name: &str) -> FakeSteam {
            let dir =
                std::env::temp_dir().join(format!("drawbridge-{name}-{}", std::process::id()));
            let steam = FakeSteam(Steam {
                dir,
                language: "japanese".into(),
            });
            let library = steam.0.dir.to_string_lossy().replace('\\', "\\\\");
            steam.write(
                "steamapps/libraryfolders.vdf",
                format!(
                    r#""libraryfolders" {{ "0" {{ "path" "{library}" }} "1" {{ "path" "Q:\\none" }} }}"#
                ),
            );
            steam.write(
                "userdata/1/config/localconfig.vdf",
                r#""UserLocalConfigStore" { "Software" { "valve" { "Steam" { "Apps" {
                    "10" { "LastPlayed" "1700000000" "Playtime" "90" }
                    "40" { "LastPlayed" "0" "Playtime" "5" } } } } } }"#,
            );
            steam
        }

        fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
            let path = self.0.dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        fn install(&self, appid: u32, name: &str) {
            self.write(
                &format!("steamapps/appmanifest_{appid}.acf"),
                format!(r#""AppState" {{ "appid" "{appid}" "name" "{name}" "installdir" "Dir" }}"#),
            );
        }
    }

    impl Drop for FakeSteam {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.dir);
        }
    }

    #[test]
    fn installed_games_are_found_even_if_ownership_is_unreadable() {
        let steam = FakeSteam::new("installed");
        steam.install(10, "Game");
        steam.install(REDISTRIBUTABLES, "Steamworks Common");
        steam.write("appcache/librarycache/10/header.jpg", "");
        steam.write("appcache/librarycache/10/abc/library_capsule.jpg", "");

        let library = steam.0.library().unwrap();
        assert!(library.owned_error.is_some());
        assert_eq!(library.games.len(), 1);
        let game = &library.games[0];
        assert_eq!((game.appid, game.title.as_str()), (10, "Game"));
        let dir = game.install_dir.as_ref().unwrap();
        assert!(dir.ends_with("steamapps/common/Dir"));
        let cover = game.cover.as_ref().unwrap();
        assert!(cover.ends_with("abc/library_capsule.jpg"));
        assert_eq!(game.played_seconds, 5400);
        assert_eq!(game.last_played, Some(1_700_000_000));
    }

    #[test]
    fn owned_games_are_found_without_being_installed() {
        let steam = FakeSteam::new("owned");
        steam.install(10, "Installed");
        let apps = [
            (10, "Installed", None, "Game"),
            (20, "Owned", Some("持っているゲーム"), "game"),
            (30, "Soundtrack", None, "Music"),
            (40, "Played free game", None, "game"),
            (50, "Free game", None, "game"),
            (60, "Someone else's", None, "game"),
        ];
        for (appid, name, japanese, kind) in apps {
            steam.write(
                &format!("appcache/appinfo/appinfo_{appid}.vdf"),
                vdf::tests::appinfo(appid, name, japanese, kind),
            );
        }
        steam.write(
            "appcache/packageinfo.vdf",
            vdf::tests::packageinfo(&[(0, &[40, 50]), (7, &[10, 20, 30])]),
        );
        steam.write("appcache/librarycache/20/library_600x900.jpg", "");
        steam.write(
            "appcache/librarycache/20/a/library_600x900_japanese.jpg",
            "",
        );

        let library = steam.0.library().unwrap();
        assert_eq!(library.owned_error, None);
        let titles: Vec<_> = library
            .games
            .iter()
            .map(|game| (game.title.as_str(), game.install_dir.is_some()))
            .collect();
        assert_eq!(
            titles,
            [
                ("Installed", true),
                ("Played free game", false),
                ("持っているゲーム", false),
            ]
        );
        let cover = library.games[2].cover.as_ref().unwrap();
        assert!(cover.ends_with("a/library_600x900_japanese.jpg"));
    }
}
