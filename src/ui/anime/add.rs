//! アニメを名前で探して、棚に加える。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    Image, ImageFormat, IntoElement, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription, Task, Window,
    div, img, prelude::FluentBuilder as _, px,
};

use crate::app::Library;
use crate::domain::FoundAnime;
use crate::ui::components::layers::{open_dialog, show_toast};
use crate::ui::components::{
    Form, Scroll, Severity, TestId as _, TextInput, Toast, check_item, h_flex, scroll_area, v_flex,
};
use crate::ui::icon::Icon;
use crate::ui::theme::{TextRamp as _, theme};

/// 打つのを止めてから探すまで。1文字ごとに問い合わせない。
const PAUSE: Duration = Duration::from_millis(450);
/// 結果の高さ。ダイアログがウィンドウに収まるように、低いウィンドウでは縮める。
const LIST_HEIGHT: (f32, f32) = (110., ROW_HEIGHT * 6.);
/// ダイアログの、結果のほかの高さ。
const OTHERS: f32 = 360.;
const ROW_HEIGHT: f32 = 76.;
const THUMBNAIL: (f32, f32) = (42., 60.);

enum State {
    Empty,
    Searching,
    Failed(SharedString),
    Found(Vec<FoundAnime>),
}

struct AddAnime {
    library: Entity<Library>,
    query: Entity<TextInput>,
    state: State,
    /// 選んだもの。別の言葉で探し直しても、残しておく。
    chosen: Vec<FoundAnime>,
    thumbnails: HashMap<u32, Arc<Image>>,
    scroll: Scroll,
    /// 打ち直したら捨てて、前の検索を止める。
    search: Task<()>,
    _subscription: Subscription,
}

pub fn open_add_anime(library: Entity<Library>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| AddAnime::new(library, window, cx));
    open_dialog(form, window, cx);
}

impl AddAnime {
    fn new(library: Entity<Library>, window: &mut Window, cx: &mut Context<Self>) -> AddAnime {
        let query = cx.new(|cx| {
            TextInput::new("anime-query", "アニメの名前", window, cx)
                .placeholder("アニメの名前")
                .icon(Icon::Search)
                .clearable()
        });
        let subscription = cx.subscribe(&query, |this, _, _, cx| this.search(cx));
        AddAnime {
            library,
            query,
            state: State::Empty,
            chosen: Vec::new(),
            thumbnails: HashMap::new(),
            scroll: Scroll::default(),
            search: Task::ready(()),
            _subscription: subscription,
        }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let text = self.query.read(cx).text().trim().to_owned();
        cx.notify();
        if text.is_empty() {
            self.search = Task::ready(());
            self.state = State::Empty;
            return;
        }
        // 前の結果は、次が届くまで見せておく。
        if !matches!(self.state, State::Found(_)) {
            self.state = State::Searching;
        }
        self.search = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let library = this.read_with(cx, |this, _| this.library.clone());
            let Ok(library) = library else {
                return;
            };
            let found = library.read_with(cx, |library, cx| library.search_anime(text, cx));
            let found = found.await;
            this.update(cx, |this, cx| this.show(found, cx)).ok();
        });
    }

    fn show(&mut self, found: anyhow::Result<Vec<FoundAnime>>, cx: &mut Context<Self>) {
        self.scroll.jump_to(0.);
        self.state = match found {
            Ok(found) => {
                for anime in &found {
                    self.load_thumbnail(anime, cx);
                }
                State::Found(found)
            }
            Err(error) => State::Failed(format!("{error:#}").into()),
        };
        cx.notify();
    }

    fn load_thumbnail(&self, anime: &FoundAnime, cx: &mut Context<Self>) {
        let (id, url) = (anime.anilist_id, anime.thumbnail_url.clone());
        if url.is_empty() || self.thumbnails.contains_key(&id) {
            return;
        }
        let format = match url.rsplit('.').next() {
            Some("png") => ImageFormat::Png,
            Some("webp") => ImageFormat::Webp,
            _ => ImageFormat::Jpeg,
        };
        let loaded = self.library.read(cx).load_thumbnail(url, cx);
        cx.spawn(async move |this, cx| {
            let Some(bytes) = loaded.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let image = Image::from_bytes(format, bytes);
                this.thumbnails.insert(id, Arc::new(image));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle(&mut self, anime: &FoundAnime, cx: &mut Context<Self>) {
        let before = self.chosen.len();
        self.chosen
            .retain(|chosen| chosen.anilist_id != anime.anilist_id);
        if self.chosen.len() == before {
            self.chosen.push(anime.clone());
        }
        cx.notify();
    }

    fn render_row(&self, anime: &FoundAnime, cx: &Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let id = anime.anilist_id;
        let mut known = self.library.read(cx).anime().iter();
        let known = known.any(|known| known.anilist_id == id);
        let chosen = self.chosen.iter().any(|chosen| chosen.anilist_id == id);
        let episodes = anime.episodes.map(|episodes| format!("{episodes}話"));
        let details = match known {
            true => vec!["追加済み".to_owned()],
            false => vec![
                anime.season.clone(),
                anime.format.to_owned(),
                episodes.unwrap_or_default(),
                anime.studio.clone(),
            ],
        };
        let details = details.into_iter().filter(|text| !text.is_empty());
        let radius = px(theme.radius.small.min(6.));
        let thumbnail = div()
            .flex_shrink_0()
            .w(px(THUMBNAIL.0))
            .h(px(THUMBNAIL.1))
            .rounded(radius)
            .bg(theme.control_hover)
            .children(self.thumbnails.get(&id).map(|image| {
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(radius)
            }));
        let label = h_flex().gap_3().child(thumbnail).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(anime.title.clone()),
                )
                .child(
                    h_flex()
                        .caption()
                        .gap_3()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(theme.text_secondary)
                        .children(details),
                ),
        );
        let anime = anime.clone();
        check_item(
            ("found-anime", u64::from(id)),
            anime.title.clone().into(),
            chosen || known,
            ROW_HEIGHT,
            label,
            cx,
        )
        .test_id(format!("found-{id}"))
        .when(known, |this| this.opacity(0.5))
        .when(!known, |this| {
            this.on_click(cx.listener(move |this, _, _, cx| this.toggle(&anime, cx)))
        })
        .into_any_element()
    }
}

impl Form for AddAnime {
    const WIDTH: f32 = 560.;
    const SUBMIT_WIDTH: f32 = 164.;

    fn title(&self) -> SharedString {
        "アニメを追加".into()
    }

    fn submit_label(&self) -> SharedString {
        match self.chosen.len() {
            0 => "追加".into(),
            count => format!("{count}作品を追加").into(),
        }
    }

    fn submit_icon(&self) -> Icon {
        Icon::Add
    }

    fn can_submit(&self) -> bool {
        !self.chosen.is_empty()
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.query.focus_handle(cx))
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let chosen = &self.chosen;
        let count = self
            .library
            .update(cx, |library, cx| library.add_anime(chosen, cx));
        if count > 0 {
            let text = format!("{count}作品を追加しました");
            show_toast(Toast::new(Severity::Success, text), cx);
        }
        true
    }
}

impl Render for AddAnime {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = window.viewport_size().height.as_f32() - OTHERS;
        let height = height.clamp(LIST_HEIGHT.0, LIST_HEIGHT.1);
        let message = match &self.state {
            State::Empty => Some("名前で探せます".into()),
            State::Searching => Some("探しています…".into()),
            State::Failed(error) => Some(error.clone()),
            State::Found(found) if found.is_empty() => Some("見つかりませんでした".into()),
            State::Found(_) => None,
        };
        let results = match (&self.state, message) {
            (State::Found(found), None) => {
                let rows = found.iter().map(|anime| self.render_row(anime, cx));
                let rows = v_flex().pr_3().children(rows);
                scroll_area("anime-results", &self.scroll, rows)
                    .size_full()
                    .into_any_element()
            }
            (_, message) => h_flex()
                .size_full()
                .justify_center()
                .text_color(theme(cx).text_secondary)
                .children(message)
                .into_any_element(),
        };
        v_flex()
            .gap_3()
            .child(self.query.clone())
            // 結果の数で、ダイアログの大きさが変わらないようにする。
            .child(div().h(px(height)).child(results))
            .child(
                div()
                    .caption()
                    .text_color(theme(cx).text_secondary)
                    .child("AniListから探します"),
            )
    }
}
