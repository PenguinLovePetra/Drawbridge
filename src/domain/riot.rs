//! Riot Gamesの対戦の記録。

/// 記録を取り込めるゲーム。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RiotTitle {
    League,
    Tft,
}

impl RiotTitle {
    pub const ALL: [RiotTitle; 2] = [RiotTitle::League, RiotTitle::Tft];

    pub fn name(self) -> &'static str {
        match self {
            RiotTitle::League => "League of Legends",
            RiotTitle::Tft => "Teamfight Tactics",
        }
    }

    /// DBと設定に保存する値。
    pub fn key(self) -> &'static str {
        match self {
            RiotTitle::League => "lol",
            RiotTitle::Tft => "tft",
        }
    }

    pub fn from_key(key: &str) -> Option<RiotTitle> {
        RiotTitle::ALL.into_iter().find(|title| title.key() == key)
    }
}

/// 「名前#JP1」の形のRiot ID。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiotId {
    pub name: String,
    pub tag: String,
}

impl RiotId {
    pub fn parse(text: &str) -> Option<RiotId> {
        // 全角の「＃」で入力されることもある。
        let (name, tag) = text.trim().split_once(['#', '＃'])?;
        let (name, tag) = (name.trim(), tag.trim());
        (!name.is_empty() && !tag.is_empty() && !tag.contains(['#', '＃'])).then(|| RiotId {
            name: name.to_owned(),
            tag: tag.to_owned(),
        })
    }
}

/// 1回の対戦。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiotMatch {
    pub id: String,
    pub started_at: i64,
    pub seconds: i64,
    /// 「勝利 Ahri 8/2/11」や「3位」。プレイ履歴のメモにする。
    pub result: String,
    /// 使ったチャンピオン。いちばん多いものを、カバー画像にする。
    pub champions: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_riot_id_has_a_name_and_a_tag() {
        let id = RiotId::parse(" Hide on bush ＃KR1 ").unwrap();
        assert_eq!((&*id.name, &*id.tag), ("Hide on bush", "KR1"));
        for wrong in ["", "name", "#JP1", "name#", "a#b#c"] {
            assert_eq!(RiotId::parse(wrong), None, "{wrong}");
        }
    }
}
