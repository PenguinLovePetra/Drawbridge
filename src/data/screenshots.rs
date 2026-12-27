//! PCに残っている、そのゲームのスクリーンショットを探す。

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_AppCaptures, FOLDERID_Screenshots, SHGetKnownFolderPath,
};
use windows_sys::core::GUID;

use super::steam;
use crate::domain::{Game, Screenshot, Session, was_playing};

/// 選ぶ画面に出す数。
const MOST: usize = 500;

/// 新しい順。
///
/// ゲームが自分のフォルダに撮ったものは、すべて出す。Windowsのフォルダにはほかの画像も入るので、
/// 遊んでいる間に撮ったものだけにする。
pub fn find(game: &Game, sessions: &[Session]) -> Vec<Screenshot> {
    let mut own = Vec::new();
    if let Some(appid) = game.steam_appid {
        own.extend(steam::screenshot_dirs(appid));
    }
    own.extend(game.install_dir.iter().map(|dir| dir.join("Screenshots")));
    let shared = [&FOLDERID_Screenshots, &FOLDERID_AppCaptures];
    let shared: Vec<PathBuf> = shared.into_iter().filter_map(known_folder).collect();
    collect(&own, &shared, sessions)
}

fn collect(own: &[PathBuf], shared: &[PathBuf], sessions: &[Session]) -> Vec<Screenshot> {
    let mut found: Vec<Screenshot> = own.iter().flat_map(|dir| pictures_in(dir)).collect();
    let shared = shared.iter().flat_map(|dir| pictures_in(dir));
    found.extend(shared.filter(|shot| was_playing(sessions, shot.taken_at)));
    found.sort_by(|a, b| {
        let newer = b.taken_at.cmp(&a.taken_at);
        newer.then_with(|| a.path.cmp(&b.path))
    });
    found.dedup();
    found.truncate(MOST);
    found
}

/// フォルダがなければ、何もない。
fn pictures_in(dir: &Path) -> Vec<Screenshot> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let taken = files.filter_map(|file| {
        let path = file.path();
        let extension = path.extension()?.to_string_lossy().to_lowercase();
        if !["png", "jpg", "jpeg", "webp", "bmp"].contains(&extension.as_str()) {
            return None;
        }
        let modified = file.metadata().ok()?.modified().ok()?;
        let taken_at = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
        Some(Screenshot {
            path,
            taken_at: i64::try_from(taken_at).ok()?,
        })
    });
    taken.collect()
}

/// 場所を変えてあっても、Windowsに聞けば分かる。
fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut text = std::ptr::null_mut();
    // SAFETY: 成功すると、終わりが0の文字列が1つ渡される。写し終えたら、必ず返す。
    // 失敗したときは空のままで、空を返しても害はない。
    unsafe {
        let result = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut text);
        let path = (result == 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|&ix| *text.add(ix) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(text, length)).into()
        });
        CoTaskMemFree(text.cast());
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::store::tests::TestStore;

    #[test]
    fn shared_folders_give_only_what_was_taken_while_playing() {
        let store = TestStore::new();
        let (own, shared) = (store.dir.join("own"), store.dir.join("shared"));
        let write = |dir: &Path, name: &str, time: u64| {
            std::fs::create_dir_all(dir).unwrap();
            let file = std::fs::File::create(dir.join(name)).unwrap();
            let time = UNIX_EPOCH + std::time::Duration::from_secs(time);
            file.set_modified(time).unwrap();
        };
        write(&own, "a.jpg", 100);
        write(&own, "memo.txt", 100);
        write(&shared, "b.PNG", 5_000);
        write(&shared, "c.png", 9_000);
        let session = Session {
            id: 1,
            started_at: 4_000,
            ended_at: 5_000,
            seconds: 1_000,
            manual: false,
            from_steam: false,
            memo: String::new(),
        };
        let missing = store.dir.join("missing");
        let found = collect(&[own, missing], &[shared], &[session]);
        let names = found.iter().map(|shot| shot.path.file_name().unwrap());
        assert_eq!(names.collect::<Vec<_>>(), ["b.PNG", "a.jpg"]);
    }

    #[test]
    fn windows_knows_where_screenshots_go() {
        assert!(known_folder(&FOLDERID_Screenshots).is_some_and(|dir| dir.is_absolute()));
    }
}
