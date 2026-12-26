//! 保存する前の確かめ。何が正しい入力かは、画面ではなくここで決める。

use std::path::Path;

use crate::domain::{GameInput, RiotId, RiotTitle, SessionInput, now};

/// 保存できなかった理由。`F` は、直してほしい項目。
#[derive(Debug, PartialEq, Eq)]
pub enum Rejected<F> {
    Wrong(F, &'static str),
    /// 入力は正しいが、書き込めなかった。詳しい理由は通知で伝わる。
    NotSaved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameField {
    Title,
    Exe,
    Dir,
    Cover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionField {
    Start,
    Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiotField {
    Id,
    Key,
    Titles,
}

fn require<F>(valid: bool, field: F, message: &'static str) -> Result<(), Rejected<F>> {
    match valid {
        true => Ok(()),
        false => Err(Rejected::Wrong(field, message)),
    }
}

/// `connected` なら、キーは保存してあるので、空のままでよい。
pub fn check_riot(
    id: &str,
    key: &str,
    titles: &[RiotTitle],
    connected: bool,
) -> Result<RiotId, Rejected<RiotField>> {
    let id = RiotId::parse(id).ok_or(Rejected::Wrong(
        RiotField::Id,
        "Riot IDは「名前#JP1」の形で入力してください",
    ))?;
    require(
        connected || !key.is_empty(),
        RiotField::Key,
        "APIキーを入力してください",
    )?;
    require(
        key.is_empty() || (key.starts_with("RGAPI-") && key.is_ascii()),
        RiotField::Key,
        "APIキーは「RGAPI-」で始まります",
    )?;
    require(
        !titles.is_empty(),
        RiotField::Titles,
        "取り込むゲームを選んでください",
    )?;
    Ok(id)
}

/// 起動のしかたが決まっているゲームは、フォルダーがまだなくてもよい。
pub fn check_game(
    input: &GameInput,
    cover: Option<&Path>,
    has_launcher: bool,
) -> Result<(), Rejected<GameField>> {
    require(
        !input.title.is_empty(),
        GameField::Title,
        "タイトルを入力してください",
    )?;
    require(
        input.exe_path.as_ref().is_none_or(|exe| exe.is_file()),
        GameField::Exe,
        "実行ファイルが見つかりません",
    )?;
    if let Some(dir) = &input.install_dir {
        require(
            has_launcher || dir.is_dir(),
            GameField::Dir,
            "ゲームのフォルダーが見つかりません",
        )?;
        require(
            dir.parent().is_some(),
            GameField::Dir,
            "ドライブ全体はゲームのフォルダーに指定できません",
        )?;
    }
    require(
        cover.is_none_or(Path::is_file),
        GameField::Cover,
        "カバー画像が見つかりません",
    )
}

pub fn check_session(input: &SessionInput) -> Result<(), Rejected<SessionField>> {
    require(
        input.seconds > 0,
        SessionField::Duration,
        "プレイ時間は1分以上にしてください",
    )?;
    require(
        input.started_at + input.seconds <= now() + 60,
        SessionField::Start,
        "終了時刻が未来になっています",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_games_are_rejected_with_the_field_to_fix() {
        let exe = std::env::current_exe().unwrap();
        let good = GameInput {
            title: "A".into(),
            exe_path: Some(exe.clone()),
            install_dir: exe.parent().map(Into::into),
            launch_args: String::new(),
        };
        let field = |input: &GameInput, cover: Option<&Path>, is_steam| match check_game(
            input, cover, is_steam,
        ) {
            Err(Rejected::Wrong(field, _)) => Some(field),
            _ => None,
        };
        assert_eq!(field(&good, Some(&exe), false), None);
        let missing = Path::new(r"C:\no\such\place");
        assert_eq!(field(&good, Some(missing), false), Some(GameField::Cover));
        let input = GameInput {
            title: String::new(),
            ..good.clone()
        };
        assert_eq!(field(&input, None, false), Some(GameField::Title));
        let input = GameInput {
            exe_path: Some(missing.into()),
            ..good.clone()
        };
        assert_eq!(field(&input, None, false), Some(GameField::Exe));
        let mut input = GameInput {
            install_dir: Some(missing.into()),
            ..good
        };
        assert_eq!(field(&input, None, false), Some(GameField::Dir));
        assert_eq!(field(&input, None, true), None);
        input.install_dir = Some(r"C:\".into());
        assert_eq!(field(&input, None, true), Some(GameField::Dir));
    }

    #[test]
    fn sessions_must_have_a_length_and_be_over() {
        let session = |started_at, seconds| {
            check_session(&SessionInput {
                started_at,
                seconds,
                memo: String::new(),
            })
        };
        assert_eq!(session(now() - 3600, 3600), Ok(()));
        assert!(session(now() - 3600, 0).is_err());
        assert!(session(now() - 3600, 7200).is_err());
    }

    #[test]
    fn a_riot_key_is_needed_only_the_first_time() {
        let all = RiotTitle::ALL;
        let wrong = |result: Result<RiotId, Rejected<RiotField>>| match result {
            Err(Rejected::Wrong(field, _)) => Some(field),
            _ => None,
        };
        let check = |id, key, connected| wrong(check_riot(id, key, &all, connected));
        assert_eq!(check("名前", "RGAPI-1", false), Some(RiotField::Id));
        assert_eq!(check("名前#JP1", "", false), Some(RiotField::Key));
        assert_eq!(check("名前#JP1", "abc", true), Some(RiotField::Key));
        assert_eq!(check("名前#JP1", "", true), None);
        let none = check_riot("名前#JP1", "RGAPI-1", &[], false);
        assert_eq!(wrong(none), Some(RiotField::Titles));
    }
}
