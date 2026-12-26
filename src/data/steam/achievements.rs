//! 実績をいくつ解除したか。Steamが、ライブラリの表示のために置いているファイルから読む。

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::domain::Achievements;

/// `librarycache` フォルダにあるもの。一度もライブラリで開いていないゲームは含まれない。
pub fn read_folder(dir: &Path) -> HashMap<u32, Achievements> {
    let mut found = HashMap::new();
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let read = || serde_json::from_slice(&std::fs::read(&path).ok()?).ok();
        let counts = match (name, name.parse()) {
            ("achievement_progress", _) => read().map(|json| summary(&json)).unwrap_or_default(),
            (_, Ok(appid)) => read()
                .and_then(|json| Some((appid, one_game(&json)?)))
                .into_iter()
                .collect(),
            _ => continue,
        };
        for (appid, counts) in counts {
            // 2つのファイルは、別々のときに書かれる。実績は減らないので、多い方が新しい。
            let known = found.entry(appid).or_insert(counts);
            if known.unlocked < counts.unlocked {
                *known = counts;
            }
        }
    }
    found.retain(|_, counts| counts.total > 0);
    found
}

fn count(json: &Value, unlocked: &str, total: &str) -> Option<Achievements> {
    let number = |key| u32::try_from(json.get(key)?.as_u64()?).ok();
    Some(Achievements {
        unlocked: number(unlocked)?,
        total: number(total)?,
    })
}

/// `[["achievements", {"data": {"nAchieved": 1, "nTotal": 2}}], …]`
fn one_game(json: &Value) -> Option<Achievements> {
    let entries = json.as_array()?;
    let entry = entries
        .iter()
        .find(|entry| entry.get(0).and_then(Value::as_str) == Some("achievements"))?;
    count(entry.get(1)?.get("data")?, "nAchieved", "nTotal")
}

/// `{"mapCache": [[appid, {"unlocked": 1, "total": 2}], …]}`
fn summary(json: &Value) -> Vec<(u32, Achievements)> {
    let entries = json.get("mapCache").and_then(Value::as_array);
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let appid = u32::try_from(entry.get(0)?.as_u64()?).ok()?;
            Some((appid, count(entry.get(1)?, "unlocked", "total")?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newer_of_two_files_is_used() {
        let dir = std::env::temp_dir().join(format!("drawbridge-achieve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write(
            "10.json",
            r#"[["badge", {}], ["achievements", {"version": 2, "data": {"nAchieved": 3, "nTotal": 9}}]]"#,
        );
        write(
            "20.json",
            r#"[["achievements", {"data": {"nAchieved": 0, "nTotal": 0}}]]"#,
        );
        write("30.json", "壊れた");
        write(
            "achievement_progress.json",
            r#"{"mapCache": [[10, {"unlocked": 4, "total": 9}], [40, {"unlocked": 5, "total": 5}]]}"#,
        );
        let mut found: Vec<_> = read_folder(&dir).into_iter().collect();
        std::fs::remove_dir_all(&dir).unwrap();
        found.sort_by_key(|&(appid, _)| appid);
        let of = |unlocked, total| Achievements { unlocked, total };
        assert_eq!(found, [(10, of(4, 9)), (40, of(5, 5))]);
        assert!(read_folder(&dir).is_empty());
    }
}
