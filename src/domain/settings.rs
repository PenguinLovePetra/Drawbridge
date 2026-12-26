//! 設定。保存するときの名前と値の形も、すべてここで決める。

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{RiotTitle, SortKey};

/// アプリ全体の動き。動きの種類が増えても、選ぶのはここだけにする。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// Windowsの「アニメーション効果」に合わせる。
    #[default]
    System,
    On,
    Off,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::System, Motion::On, Motion::Off];

    pub fn label(self) -> &'static str {
        match self {
            Motion::System => "Windowsに合わせる",
            Motion::On => "オン",
            Motion::Off => "オフ",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Motion::System => "system",
            Motion::On => "on",
            Motion::Off => "off",
        }
    }
}

/// ゲームの一覧の見せ方。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListView {
    #[default]
    Grid,
    Table,
}

impl ListView {
    const ALL: [ListView; 2] = [ListView::Grid, ListView::Table];

    fn key(self) -> &'static str {
        match self {
            ListView::Grid => "grid",
            ListView::Table => "table",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// スタイルの `key`。空なら、まだ選んでいない。
    pub style: String,
    /// スタイルごとに選んだ色。スタイルを戻すと、色も前に選んだものに戻る。
    /// 空のキーは、色を1つだけ保存していた頃の値で、まだ選んでいないスタイルに使う。
    colors: BTreeMap<String, String>,
    pub motion: Motion,
    pub view: ListView,
    pub sort: SortKey,
    /// 並び順の名前が表す向きの、逆にする。
    pub reversed: bool,
    /// 一覧から削除したか、加えないと決めたSteamゲームのappid。自分で選ぶまでは戻さない。
    pub hidden: BTreeSet<u32>,
    /// 記録を取り込むRiot ID。空なら、つないでいない。APIキーはここには書かない。
    pub riot_id: String,
    pub riot_titles: BTreeSet<RiotTitle>,
}

impl Settings {
    /// 保存した値から作る。ないものや知らない値は、初期値にする。
    pub fn load(saved: &HashMap<String, String>) -> Settings {
        let text = |key: &str| saved.get(key).map(String::as_str);
        let (old_style, old_color) = split_old_theme(text("theme").unwrap_or_default());
        let sort = text("games.sort").unwrap_or_default();
        let (reversed, sort) = match sort.strip_prefix('-') {
            Some(sort) => (true, sort),
            None => (false, sort),
        };
        Settings {
            style: text("theme.style").unwrap_or(old_style).to_owned(),
            colors: text("theme.color")
                .unwrap_or(old_color)
                .split(',')
                .map(|entry| entry.split_once(':').unwrap_or(("", entry)))
                .map(|(style, color)| (style.to_owned(), color.to_owned()))
                .collect(),
            motion: Motion::ALL
                .into_iter()
                .find(|motion| text("motion") == Some(motion.key()))
                .unwrap_or_default(),
            view: ListView::ALL
                .into_iter()
                .find(|view| text("games.view") == Some(view.key()))
                .unwrap_or_default(),
            sort: SortKey::from_key(sort).unwrap_or(SortKey::RecentlyPlayed),
            reversed,
            hidden: text("steam.hidden")
                .unwrap_or_default()
                .split(',')
                .filter_map(|appid| appid.parse().ok())
                .collect(),
            riot_id: text("riot.id").unwrap_or_default().to_owned(),
            riot_titles: match text("riot.titles") {
                Some(titles) => titles.split(',').filter_map(RiotTitle::from_key).collect(),
                None => RiotTitle::ALL.into(),
            },
        }
    }

    pub fn color_of(&self, style: &str) -> &str {
        let color = self.colors.get(style).or_else(|| self.colors.get(""));
        color.map_or("", String::as_str)
    }

    pub fn set_color(&mut self, style: &str, color: &str) {
        self.colors.insert(style.to_owned(), color.to_owned());
    }

    /// 保存する名前と値。
    pub fn entries(&self) -> [(&'static str, String); 8] {
        let hidden: Vec<String> = self.hidden.iter().map(u32::to_string).collect();
        let colors: Vec<String> = self
            .colors
            .iter()
            .map(|(style, color)| format!("{style}:{color}"))
            .collect();
        let riot_titles = self.riot_titles.iter().map(|title| title.key());
        let riot_titles: Vec<&str> = riot_titles.collect();
        let direction = if self.reversed { "-" } else { "" };
        [
            ("theme.style", self.style.clone()),
            ("theme.color", colors.join(",")),
            ("motion", self.motion.key().to_owned()),
            ("games.view", self.view.key().to_owned()),
            ("games.sort", format!("{direction}{}", self.sort.key())),
            ("steam.hidden", hidden.join(",")),
            ("riot.id", self.riot_id.clone()),
            ("riot.titles", riot_titles.join(",")),
        ]
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings::load(&HashMap::new())
    }
}

/// 0.3までは、スタイルと色を1つの値で保存していた。
fn split_old_theme(theme: &str) -> (&str, &str) {
    match theme {
        "signal-light" => ("signal", "yellow"),
        color => ("", color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(saved: &[(&str, &str)]) -> Settings {
        let saved = saved.iter();
        Settings::load(&saved.map(|&(k, v)| (k.into(), v.into())).collect())
    }

    #[test]
    fn settings_are_read_back() {
        for (motion, view, reversed) in [
            (Motion::System, ListView::Grid, false),
            (Motion::On, ListView::Table, true),
            (Motion::Off, ListView::Table, false),
        ] {
            let settings = Settings {
                style: "signal".into(),
                colors: [("soft", "dark"), ("signal", "yellow")]
                    .map(|(style, color)| (style.into(), color.into()))
                    .into(),
                motion,
                view,
                sort: SortKey::Rating,
                reversed,
                hidden: [30, 10].into(),
                riot_id: "名前#JP1".into(),
                riot_titles: [RiotTitle::Tft].into(),
            };
            let saved = settings.entries().map(|(key, value)| (key.into(), value));
            assert_eq!(Settings::load(&saved.into()), settings);
        }
    }

    #[test]
    fn each_style_remembers_its_own_color() {
        let mut settings = load(&[("theme.color", "light-red")]);
        settings.set_color("signal", "yellow");
        let saved = settings.entries().map(|(key, value)| (key.into(), value));
        let settings = Settings::load(&saved.into());
        assert_eq!(settings.color_of("signal"), "yellow");
        assert_eq!(settings.color_of("soft"), "light-red");
    }

    #[test]
    fn values_of_older_versions_still_work() {
        let settings = load(&[("theme", "light-red"), ("steam.hidden", "1905180")]);
        assert_eq!(
            (&*settings.style, settings.color_of("soft")),
            ("", "light-red")
        );
        assert!(settings.hidden.contains(&1905180));
        let settings = load(&[("theme", "signal-light"), ("games.sort", "-title")]);
        assert_eq!(settings.color_of(&settings.style), "yellow");
        assert_eq!((settings.sort, settings.reversed), (SortKey::Title, true));
        assert_eq!(load(&[("games.sort", "?"), ("motion", "?")]), load(&[]));
    }
}
