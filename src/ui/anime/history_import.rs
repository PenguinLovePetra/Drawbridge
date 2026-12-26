//! 配信サービスから書き出した視聴履歴を読み、AniListと突き合わせて加える。

use std::ops::Range;
use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, ExternalPaths, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window,
    div, prelude::FluentBuilder as _, px, uniform_list,
};

use crate::app::{Library, WORKS_AT_ONCE};
use crate::domain::{MatchedAnime, WatchedWork, format_date};
use crate::ui::components::layers::{open_dialog, show_toast};
use crate::ui::components::{
    Button, Form, Scroll, Severity, TestId as _, Toast, check_item, check_row, h_flex, scrollbar,
    steady, tooltip, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

/// 中身の高さ。ダイアログがウィンドウに収まるように、低いウィンドウでは縮める。
const HEIGHT: (f32, f32) = (190., 440.);
/// ダイアログの、中身のほかの高さ。
const OTHERS: f32 = 270.;
const ROW_HEIGHT: f32 = 60.;

/// 履歴のファイルを受け取れる場所。名前、かかる時間、手順、ページ。
const SOURCES: [(&str, &str, &str, &str); 3] = [
    (
        "Prime Video",
        "数日",
        "「Prime Video」を選んで請求する。メールで届いたZIPを開き、中の視聴履歴のCSVを選ぶ",
        "https://www.amazon.co.jp/hz/privacy-central/data-requests/preview.html",
    ),
    (
        "Prime Video（スクリプト）",
        "すぐ",
        "Amazonではなく個人が公開しているもの。使う前に、ページの注意書きを確かめる",
        "https://github.com/twocaretcat/watch-history-exporter-for-amazon-prime-video",
    ),
    (
        "Netflix",
        "すぐ",
        "いちばん下の「すべてダウンロード」を押す",
        "https://www.netflix.com/viewingactivity",
    ),
];

enum State {
    /// ファイルを選ぶ前。前に選んだファイルが読めなかったときは、その理由。
    Start(Option<SharedString>),
    Reading,
    /// 調べた作品の数と、全部の数。
    Matching(usize, usize),
    Failed(SharedString),
    Done,
}

struct Row {
    matched: MatchedAnime,
    chosen: bool,
}

struct HistoryImport {
    library: Entity<Library>,
    state: State,
    rows: Vec<Row>,
    list: UniformListScrollHandle,
    scroll: Scroll,
}

/// `path` があれば、すぐに読み始める。
pub fn open_history_import(
    library: Entity<Library>,
    path: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| {
        let list = UniformListScrollHandle::new();
        let mut form = HistoryImport {
            library,
            state: State::Start(None),
            rows: Vec::new(),
            scroll: Scroll::of(&list),
            list,
        };
        if let Some(path) = path {
            form.read(path, cx);
        }
        form
    });
    open_dialog(form, window, cx);
}

impl HistoryImport {
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.read(path, cx)).ok();
            }
        })
        .detach();
    }

    fn read(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.state = State::Reading;
        self.rows.clear();
        cx.notify();
        let works = self.library.read(cx).read_watch_history(path, cx);
        cx.spawn(async move |this, cx| {
            let works = match works.await {
                Ok(works) => works,
                Err(error) => {
                    let error = SharedString::from(format!("{error:#}"));
                    this.update(cx, |this, cx| {
                        this.state = State::Start(Some(error));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let total = works.len();
            for (ix, chunk) in works.chunks(WORKS_AT_ONCE).enumerate() {
                let done = ix * WORKS_AT_ONCE;
                let chunk: Vec<WatchedWork> = chunk.to_vec();
                // 閉じたら、続きは調べない。
                let Ok(matched) = this.update(cx, |this, cx| {
                    this.state = State::Matching(done, total);
                    cx.notify();
                    this.library.read(cx).match_works(chunk, cx)
                }) else {
                    return;
                };
                let matched = matched.await;
                let failed = matched.is_err();
                this.update(cx, |this, cx| this.add_rows(matched, cx)).ok();
                if failed {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                this.state = State::Done;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 途中で失敗しても、それまでに見つかったものは取り込める。
    fn add_rows(&mut self, matched: anyhow::Result<Vec<MatchedAnime>>, cx: &mut Context<Self>) {
        match matched {
            Ok(matched) => self.rows.extend(matched.into_iter().map(|matched| Row {
                chosen: matched.certain,
                matched,
            })),
            Err(error) => self.state = State::Failed(format!("{error:#}").into()),
        }
        cx.notify();
    }

    fn chosen(&self) -> impl Iterator<Item = &MatchedAnime> {
        let chosen = self.rows.iter().filter(|row| row.chosen);
        chosen.map(|row| &row.matched)
    }

    fn render_start(&self, error: Option<&SharedString>, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let secondary = theme.text_secondary;
        let sources = SOURCES.iter().enumerate().map(|(ix, source)| {
            let &(name, wait, how, url) = source;
            h_flex()
                .h(px(42.))
                .gap_3()
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(
                    div()
                        .id(("source-wait", ix))
                        .caption()
                        .text_color(secondary)
                        .child(wait),
                )
                .child(
                    Button::new(SharedString::from(format!("source-{ix}")))
                        .icon(Icon::Open)
                        .label("受け取る")
                        .tooltip(how)
                        .on_click(move |_, _, cx| cx.open_url(url)),
                )
        });
        v_flex()
            .size_full()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_h(px(84.))
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .rounded(px(theme.radius.control))
                    .bg(theme.control)
                    .child(
                        Button::new("choose-history")
                            .icon(Icon::FolderOpen)
                            .label("CSVかJSONを選ぶ")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_file(cx))),
                    )
                    .children(error.map(|error| {
                        div()
                            .test_id("history-error")
                            .caption()
                            .px_3()
                            .text_color(theme.critical)
                            .child(error.clone())
                    })),
            )
            .child(v_flex().flex_shrink_0().children(sources))
            .into_any_element()
    }

    fn render_row(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let Row { matched, chosen } = &self.rows[ix];
        let chosen = *chosen;
        let title = SharedString::from(matched.anime.title.clone());
        let times = matched.viewings.iter().map(|viewing| viewing.watched_at);
        let dates = match (times.clone().min(), times.max()) {
            (Some(first), Some(last)) if format_date(first) != format_date(last) => {
                format!("{} – {}", format_date(first), format_date(last))
            }
            (Some(first), _) => format_date(first),
            _ => String::new(),
        };
        let content = v_flex()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.clone()),
            )
            .child(
                h_flex()
                    .caption()
                    .text_color(theme.text_secondary)
                    .child(dates),
            );
        // 名前が違えば、履歴のどれを当てたのかを見られるようにする。
        let doubt = (!matched.certain).then(|| {
            let source = format!("履歴での名前は「{}」", matched.title);
            div()
                .id(("doubt", ix))
                .flex_shrink_0()
                .tooltip(tooltip(source))
                .child(icon(Icon::CircleHint, 16.).text_color(theme.text_secondary))
        });
        check_item(("matched", ix), title, chosen, ROW_HEIGHT, content, cx)
            .test_id(format!("matched-{}", matched.anime.anilist_id))
            .children(doubt)
            .child(
                div()
                    .caption()
                    .flex_shrink_0()
                    .text_color(theme.text_secondary)
                    .child(format!("{}話", matched.viewings.len())),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.rows[ix].chosen = !chosen;
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let secondary = theme.text_secondary;
        let progress = match &self.state {
            State::Matching(done, total) => Some(
                steady(
                    format!("{done} / {total}作品を確認"),
                    format!("{total} / {total}作品を確認"),
                )
                .text_right(),
            ),
            State::Reading => Some(div().child("読んでいます…")),
            _ => None,
        };
        let all = !self.rows.is_empty() && self.rows.iter().all(|row| row.chosen);
        let select_all = check_row("history-all", "すべて選択".into(), all, cx)
            .test_id("history-all")
            .children(progress.map(|this| this.caption().text_color(secondary)))
            .on_click(cx.listener(move |this, _, _, cx| {
                for row in &mut this.rows {
                    row.chosen = !all;
                }
                cx.notify();
            }));
        let error = match &self.state {
            State::Failed(error) => Some(error.clone()),
            State::Done if self.rows.is_empty() => Some("アニメは見つかりませんでした".into()),
            _ => None,
        };
        let list = uniform_list(
            "history-works",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|ix| this.render_row(ix, cx)).collect::<Vec<_>>()
            }),
        );
        v_flex()
            .size_full()
            .child(select_all)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(theme.divider)
                    .child(list.track_scroll(&self.list).size_full())
                    .child(self.scroll.driver())
                    .child(scrollbar("history-works", &self.scroll)),
            )
            .children(error.map(|error| div().caption().pt_2().text_color(secondary).child(error)))
            .into_any_element()
    }
}

impl Form for HistoryImport {
    const WIDTH: f32 = 560.;
    const SUBMIT_WIDTH: f32 = 176.;

    fn title(&self) -> SharedString {
        "視聴履歴を取り込む".into()
    }

    fn submit_label(&self) -> SharedString {
        match self.chosen().count() {
            0 => "取り込む".into(),
            count => format!("{count}作品を取り込む").into(),
        }
    }

    fn submit_icon(&self) -> Icon {
        Icon::ArrowDownload
    }

    fn can_submit(&self) -> bool {
        self.chosen().next().is_some()
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let chosen: Vec<&MatchedAnime> = self.chosen().collect();
        let (added, episodes) = self
            .library
            .update(cx, |library, cx| library.import_viewings(&chosen, cx));
        let text = match (added, episodes) {
            (0, 0) => "新しい記録はありませんでした".to_owned(),
            (0, episodes) => format!("{episodes}話を記録しました"),
            (added, episodes) => format!("{added}作品を追加し、{episodes}話を記録しました"),
        };
        show_toast(Toast::new(Severity::Success, text), cx);
        true
    }
}

impl Render for HistoryImport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = window.viewport_size().height.as_f32() - OTHERS;
        let hover = theme(cx).control;
        let content = match &self.state {
            State::Start(error) => self.render_start(error.clone().as_ref(), cx),
            _ => self.render_rows(cx),
        };
        div()
            .id("history-import")
            // 段階が進んでも、ダイアログの大きさは変えない。
            .h(px(height.clamp(HEIGHT.0, HEIGHT.1)))
            .when(matches!(self.state, State::Start(_)), |this| {
                this.drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(hover))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        if let Some(path) = paths.paths().first() {
                            this.read(path.clone(), cx);
                        }
                    }))
            })
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::domain::{FoundAnime, Viewing, WatchStatus};
    use crate::ui::tests::Ui;

    fn matched(id: u32, episodes: &[u32], certain: bool) -> MatchedAnime {
        MatchedAnime {
            anime: FoundAnime {
                anilist_id: id,
                title: format!("アニメ{id}"),
                thumbnail_url: String::new(),
                cover_url: String::new(),
                format: "TV",
                episodes: Some(3),
                minutes: Some(24),
                season: String::new(),
                studio: String::new(),
            },
            viewings: episodes
                .iter()
                .map(|&episode| Viewing {
                    episode,
                    watched_at: 1_700_000_000 + i64::from(episode),
                })
                .collect(),
            title: "履歴の名前".into(),
            certain,
        }
    }

    #[gpui::test]
    async fn only_the_checked_works_are_imported(cx: &mut TestAppContext) {
        let mut ui = Ui::open(cx, &[]).await;
        let library = ui.library_entity();
        let form = ui.cx.update(|window, cx| {
            let list = UniformListScrollHandle::new();
            let form = cx.new(|_| HistoryImport {
                library: library.clone(),
                state: State::Done,
                rows: Vec::new(),
                scroll: Scroll::of(&list),
                list,
            });
            open_dialog(form.clone(), window, cx);
            form
        });
        form.update(&mut ui.cx, |form, cx| {
            let found = vec![
                matched(1, &[1, 2, 3], true),
                matched(2, &[1], false),
                matched(3, &[1], true),
            ];
            form.add_rows(Ok(found), cx);
        });
        ui.click("matched-3");
        ui.click("ok");
        ui.library(|library| {
            let anime = library.anime();
            assert_eq!(anime.len(), 1, "確かでないものは、選ぶまで加えない");
            assert_eq!(anime[0].watched, 3);
            assert_eq!(anime[0].status, WatchStatus::Finished);
            assert_eq!(anime[0].last_watched, Some(1_700_000_003));
        });
    }

    #[gpui::test]
    async fn an_unreadable_file_is_explained(cx: &mut TestAppContext) {
        let mut ui = Ui::open(cx, &[]).await;
        let library = ui.library_entity();
        ui.cx.update(|window, cx| {
            let path = PathBuf::from("ない.csv");
            open_history_import(library.clone(), Some(path), window, cx);
        });
        assert!(ui.exists("history-error") && ui.exists("choose-history"));
    }
}
