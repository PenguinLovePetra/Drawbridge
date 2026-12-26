//! Riot Gamesの記録の取り込み。

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Context, Task, WeakEntity};

use super::check::{Rejected, RiotField, check_riot};
use super::library::{Library, LibraryEvent};
use crate::data::riot::{self, Account, Failure};
use crate::data::secret::RIOT_KEY;
use crate::data::store;
use crate::domain::{RiotId, RiotTitle};

/// 上限に達したと言われたときに、念のため余分に待つ時間。
const MARGIN: Duration = Duration::from_secs(1);
/// カバー画像にできるか試す、よく使うチャンピオンの数。
const FACES: usize = 5;

/// 取り込みの様子。
#[derive(Default)]
pub struct RiotImport {
    /// 途中なら、終わった件数と、見つけた件数。
    progress: Option<(usize, usize)>,
    _task: Option<Task<()>>,
}

impl Library {
    /// つないであるRiot ID。
    pub fn riot_id(&self) -> Option<&str> {
        Some(self.settings().riot_id.as_str()).filter(|id| !id.is_empty())
    }

    pub fn riot_progress(&self) -> Option<(usize, usize)> {
        self.riot.progress
    }

    /// `key` が空なら、前に保存したものを使う。
    pub fn connect_riot(
        &mut self,
        id: &str,
        key: &str,
        titles: &[RiotTitle],
        cx: &mut Context<Self>,
    ) -> Result<(), Rejected<RiotField>> {
        let key = key.trim();
        let id = check_riot(id, key, titles, self.riot_id().is_some())?;
        if !key.is_empty() {
            self.report(RIOT_KEY.save(key), cx)
                .ok_or(Rejected::NotSaved)?;
        }
        self.change_settings(cx, |settings| {
            settings.riot_id = format!("{}#{}", id.name, id.tag);
            settings.riot_titles = titles.iter().copied().collect();
        });
        self.import_from_riot(true, cx);
        Ok(())
    }

    /// 取り込んだ記録は残し、キーを消す。
    pub fn disconnect_riot(&mut self, cx: &mut Context<Self>) {
        self.riot = RiotImport::default();
        self.report(RIOT_KEY.delete(), cx);
        self.change_settings(cx, |settings| settings.riot_id.clear());
    }

    /// 新しい対戦を取り込む。`asked` は、自分で頼んだとき。頼んでいなければ、失敗も知らせない。
    pub fn import_from_riot(&mut self, asked: bool, cx: &mut Context<Self>) {
        let Some(id) = self.riot_id().and_then(RiotId::parse) else {
            return;
        };
        let titles: Vec<RiotTitle> = self.settings().riot_titles.iter().copied().collect();
        self.riot.progress = Some((0, 0));
        cx.notify();
        // 途中でもう一度頼まれたら、前の取り込みはやめる。済んだ分は残っている。
        self.riot._task = Some(cx.spawn(async move |this, cx| {
            let result = import(&this, id, &titles, cx).await;
            this.update(cx, |library, cx| {
                library.riot.progress = None;
                cx.notify();
                match result {
                    Ok(0) if !asked => {}
                    Ok(count) => cx.emit(LibraryEvent::MatchesImported(count)),
                    Err(error) if asked => {
                        library.report::<()>(Err(error), cx);
                    }
                    Err(_) => {}
                }
            })
            .ok();
        }));
    }
}

/// 通信は裏で行う。混んでいると言われたら、待ってから同じことを頼む。
async fn request<T: Send + 'static>(
    cx: &AsyncApp,
    ask: impl Fn() -> Result<T, Failure> + Clone + Send + 'static,
) -> Result<T> {
    loop {
        let ask = ask.clone();
        let asked = cx.background_executor().spawn(async move { ask() });
        match asked.await {
            Ok(found) => return Ok(found),
            Err(Failure::Busy(wait)) => {
                cx.background_executor().timer(wait + MARGIN).await;
            }
            Err(Failure::Failed(error)) => return Err(error),
        }
    }
}

/// 加えた対戦の数を返す。1件ずつ保存するので、途中で閉じても、次はその続きになる。
async fn import(
    this: &WeakEntity<Library>,
    id: RiotId,
    titles: &[RiotTitle],
    cx: &mut AsyncApp,
) -> Result<usize> {
    let account = request(cx, move || {
        let key = RIOT_KEY.load();
        let key = key.context("Riot APIキーが保存されていません")?;
        Account::find(&id, &key)
    })
    .await?;
    // 先にすべて数えて、どこまで進んだかを見せられるようにする。
    let mut waiting = Vec::new();
    for &title in titles {
        let mut start = 0;
        loop {
            let account = account.clone();
            let ids = request(cx, move || account.match_ids(title, start)).await?;
            let last = ids.len() < riot::PAGE;
            let new = this.read_with(cx, |library, _| library.store().unknown_matches(ids))??;
            waiting.extend(new.into_iter().map(|id| (title, id)));
            start += riot::PAGE;
            if last {
                break;
            }
        }
    }
    let total = waiting.len();
    let mut count = 0;
    let mut champions: HashMap<RiotTitle, HashMap<String, usize>> = HashMap::new();
    for (done, (title, id)) in waiting.into_iter().enumerate() {
        this.update(cx, |library, cx| {
            library.riot.progress = Some((done, total));
            cx.notify();
        })?;
        let (ask, asked) = (account.clone(), id.clone());
        let found = request(cx, move || {
            let found = ask.find_match(title, &asked)?;
            Ok((found, riot::install_dir(title)))
        });
        let (found, dir) = found.await?;
        count += usize::from(found.is_some());
        this.update(cx, |library, cx| {
            library.edit(cx, |store| {
                // 残っていない対戦のためだけに、ゲームを加えない。
                if found.is_none() && !store.has_riot_game(title)? {
                    return Ok(());
                }
                let game = store.riot_game(title, dir.as_deref())?;
                store.add_match(game, &id, found.as_ref())
            })
        })?
        .context("対戦の記録を保存できませんでした")?;
        let used = champions.entry(title).or_default();
        for name in found.into_iter().flat_map(|found| found.champions) {
            *used.entry(name).or_default() += 1;
        }
    }
    for (title, used) in champions {
        find_cover(this, title, used, cx).await?;
    }
    Ok(count)
}

/// カバーがなければ、いちばんよく使うチャンピオンの絵にする。
async fn find_cover(
    this: &WeakEntity<Library>,
    title: RiotTitle,
    used: HashMap<String, usize>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let wanting = this.read_with(cx, |library, _| {
        let mut games = library.games().iter();
        let game = games.find(|game| game.riot == Some(title) && game.cover_path.is_none())?;
        Some((game.id, library.store().covers_dir().to_owned()))
    })?;
    let Some((id, covers_dir)) = wanting else {
        return Ok(());
    };
    let mut used: Vec<(String, usize)> = used.into_iter().collect();
    used.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let cover = cx.background_executor().spawn(async move {
        // ミニオンなど、絵のないものもある。
        let mut arts = used.iter().take(FACES);
        let art = arts.find_map(|(name, _)| riot::champion_art(name).ok())?;
        store::save_cover(&covers_dir, &id.to_string(), &art).ok()
    });
    if let Some(cover) = cover.await {
        this.update(cx, |library, cx| {
            library.edit(cx, |store| store.replace_cover(id, &cover));
        })?;
    }
    Ok(())
}
