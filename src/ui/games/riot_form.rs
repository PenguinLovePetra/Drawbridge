//! Riot IDとAPIキーを入れて、対戦の記録を取り込めるようにする。

use std::collections::BTreeSet;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};

use super::forms::{field, focus_wrong_field};
use crate::app::{Library, RiotField};
use crate::domain::RiotTitle;
use crate::ui::components::layers::open_dialog;
use crate::ui::components::{
    Button, Form, TestId as _, TextInput, check_row, h_flex, tooltip, v_flex,
};
use crate::ui::icon::Icon;

/// APIキーを作るページ。
const KEY_PAGE: &str = "https://developer.riotgames.com/";

struct RiotForm {
    library: Entity<Library>,
    id: Entity<TextInput>,
    key: Entity<TextInput>,
    titles: BTreeSet<RiotTitle>,
    error: Option<&'static str>,
}

pub fn open_riot_form(library: Entity<Library>, window: &mut Window, cx: &mut App) {
    let known = library.read(cx).riot_id().map(str::to_owned);
    let mut titles = library.read(cx).settings().riot_titles.clone();
    if titles.is_empty() {
        titles = RiotTitle::ALL.into();
    }
    let hint = match known {
        Some(_) => "保存したキーを使う",
        None => "RGAPI-…",
    };
    let form = RiotForm {
        library,
        id: cx.new(|cx| {
            TextInput::new("riot-id", "Riot ID", window, cx)
                .placeholder("名前#JP1")
                .initial_text(known.unwrap_or_default())
        }),
        key: cx.new(|cx| {
            TextInput::new("riot-key", "APIキー", window, cx)
                .placeholder(hint)
                .secret()
        }),
        titles,
        error: None,
    };
    let form = cx.new(|_| form);
    open_dialog(form, window, cx);
}

impl Form for RiotForm {
    fn title(&self) -> SharedString {
        "Riot Gamesの記録".into()
    }

    fn submit_label(&self) -> SharedString {
        "取り込む".into()
    }

    fn submit_icon(&self) -> Icon {
        Icon::ArrowDownload
    }

    fn error(&self) -> Option<SharedString> {
        self.error.map(Into::into)
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        let connected = self.library.read(cx).riot_id().is_some();
        let first = if connected { &self.key } else { &self.id };
        Some(first.focus_handle(cx))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let id = self.id.read(cx).text().to_owned();
        let key = self.key.read(cx).text().to_owned();
        let titles: Vec<RiotTitle> = self.titles.iter().copied().collect();
        let result = self.library.update(cx, |library, cx| {
            library.connect_riot(&id, &key, &titles, cx)
        });
        let input = |field| match field {
            RiotField::Key => self.key.clone(),
            RiotField::Id | RiotField::Titles => self.id.clone(),
        };
        self.error = focus_wrong_field(result, input, window, cx);
        self.error.is_none()
    }
}

impl Render for RiotForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let titles = RiotTitle::ALL.map(|title| {
            let checked = self.titles.contains(&title);
            check_row(title.key(), title.name().into(), checked, cx)
                .test_id(format!("riot-{}", title.key()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.titles.remove(&title) {
                        this.titles.insert(title);
                    }
                    cx.notify();
                }))
        });
        let key = h_flex()
            .gap_2()
            .child(div().flex_1().min_w_0().child(self.key.clone()))
            .child(
                Button::new("riot-key-page")
                    .icon(Icon::Open)
                    .label("キーを取得")
                    .on_click(|_, _, cx| cx.open_url(KEY_PAGE)),
            );
        v_flex()
            .gap_4()
            .child(field(Icon::Person, "Riot ID", self.id.clone(), cx))
            .child(
                field(Icon::Key, "APIキー", key, cx)
                    .id("riot-key-field")
                    .tooltip(tooltip("Windowsの資格情報マネージャーに保存します")),
            )
            .child(v_flex().mx(px(-8.)).children(titles))
    }
}
