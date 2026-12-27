//! PCに残っているスクリーンショットから、貼るものを選ぶダイアログ。

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Render, RenderImage, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Toggled,
    UniformListScrollHandle, Window, div, img, prelude::FluentBuilder as _, px, uniform_list,
};
use image::Frame;

use crate::app::{Library, PictureSource, picture_sample};
use crate::domain::{Screenshot, Spot, Subject, format_date_time};
use crate::ui::components::layers::open_dialog;
use crate::ui::components::{Form, Scroll, TestId as _, h_flex, scrollbar, v_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

const GAP: f32 = 12.;
/// 写真の下の、撮った日時。
const DATE: f32 = 24.;

struct ShotsForm {
    library: Entity<Library>,
    subject: Subject,
    near: Spot,
    /// 探し終わるまでは `None`。
    shots: Option<Vec<Screenshot>>,
    chosen: BTreeSet<usize>,
    /// 見えた分だけ読む。読めなかったものと、読んでいる途中のものは `None`。
    samples: HashMap<usize, Option<Arc<RenderImage>>>,
    list: UniformListScrollHandle,
    scroll: Scroll,
}

pub fn open_shots(
    library: Entity<Library>,
    subject: Subject,
    near: Spot,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| {
        let found = library.update(cx, |library, cx| library.find_screenshots(subject, cx));
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this: &mut ShotsForm, cx| {
                this.shots = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
        ShotsForm::new(library, subject, near, cx)
    });
    open_dialog(form, window, cx);
}

impl ShotsForm {
    fn new(library: Entity<Library>, subject: Subject, near: Spot, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| {
            for sample in this.samples.drain().filter_map(|(_, sample)| sample) {
                cx.drop_image(sample, None);
            }
        })
        .detach();
        let list = UniformListScrollHandle::new();
        ShotsForm {
            library,
            subject,
            near,
            shots: None,
            chosen: BTreeSet::new(),
            samples: HashMap::new(),
            scroll: Scroll::of(&list),
            list,
        }
    }

    fn sample(&mut self, ix: usize, path: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.samples.contains_key(&ix) {
            return;
        }
        self.samples.insert(ix, None);
        let sample = picture_sample(path, (480, 480), cx);
        cx.spawn(async move |this, cx| {
            let Ok(mut sample) = sample.await else {
                return;
            };
            // GPUIの画像は、青が先に来る。
            for pixel in sample.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            let sample = Arc::new(RenderImage::new(vec![Frame::new(sample)]));
            this.update(cx, |this, cx| {
                this.samples.insert(ix, Some(sample));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn render_shot(&mut self, ix: usize, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shot = self.shots.as_ref()?.get(ix)?.clone();
        self.sample(ix, shot.path, cx);
        let theme = theme(cx);
        let chosen = self.chosen.contains(&ix);
        let sample = self.samples.get(&ix).cloned().flatten();
        let date = format_date_time(shot.taken_at);
        let radius = px(theme.radius.control);
        let (ring, mark) = (theme.focus_ring(), theme.accent);
        let picture = div()
            .relative()
            .w_full()
            .h(px((width * 9. / 16.).floor()))
            .rounded(radius)
            .bg(theme.control)
            .children(sample.map(|sample| {
                // 縦に長い写真でも、枠の大きさを保つ。
                img(sample)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover)
            }))
            .child(
                // 選んだ印は、写真の色に負けないように、縁と角の両方に出す。
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .when(chosen, |this| {
                        this.border_3().border_color(mark).child(
                            h_flex()
                                .absolute()
                                .top(px(6.))
                                .right(px(6.))
                                .size(px(24.))
                                .justify_center()
                                .rounded(px(12.))
                                .bg(mark)
                                .child(icon(Icon::Checkmark, 16.).text_color(theme.accent_ink)),
                        )
                    }),
            );
        let cell = v_flex()
            .id(("shot", ix))
            .test_id(format!("shot-{ix}"))
            .role(Role::CheckBox)
            .aria_label(date.clone())
            .aria_toggled(if chosen {
                Toggled::True
            } else {
                Toggled::False
            })
            .tab_index(0)
            .cursor_pointer()
            .w(px(width))
            .rounded(radius)
            .focus_visible(move |style| style.shadow(ring))
            .child(picture)
            .child(
                div()
                    .h(px(DATE))
                    .pt(px(4.))
                    .caption()
                    .text_center()
                    .text_color(theme.text_secondary)
                    .child(date),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.chosen.remove(&ix) {
                    this.chosen.insert(ix);
                }
                cx.notify();
            }));
        Some(cell.into_any_element())
    }
}

impl Form for ShotsForm {
    const WIDTH: f32 = 780.;
    const SUBMIT_WIDTH: f32 = 140.;

    fn title(&self) -> SharedString {
        "スクリーンショットを貼る".into()
    }

    fn submit_label(&self) -> SharedString {
        match self.chosen.len() {
            0 => "貼る".into(),
            count => format!("{count}枚を貼る").into(),
        }
    }

    fn submit_icon(&self) -> Icon {
        Icon::Pin
    }

    fn can_submit(&self) -> bool {
        !self.chosen.is_empty()
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let shots = self.shots.as_deref().unwrap_or_default();
        // 撮った順に並べる。
        let chosen = self.chosen.iter().rev();
        let sources = chosen
            .filter_map(|&ix| Some(PictureSource::File(shots.get(ix)?.path.clone())))
            .collect();
        let (subject, near) = (self.subject, self.near);
        self.library.update(cx, |library, cx| {
            library.pin_pictures(subject, near, sources, cx)
        });
        true
    }
}

impl Render for ShotsForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        // ダイアログ全体がウィンドウに収まる高さにする。
        let height = (viewport.height.as_f32() - 270.).clamp(120., 480.);
        let secondary = theme(cx).text_secondary;
        let count = match &self.shots {
            None => return div().h(px(height)).into_any_element(),
            Some(shots) => shots.len(),
        };
        if count == 0 {
            return v_flex()
                .h(px(height))
                .justify_center()
                .items_center()
                .gap_2()
                .text_color(secondary)
                .child(icon(Icon::Images, 32.).text_color(secondary))
                .child(match self.subject {
                    Subject::Game(_) => "このゲームのスクリーンショットは見つかりませんでした",
                    Subject::Anime(_) => "見た日のスクリーンショットは見つかりませんでした",
                })
                .child(
                    div()
                        .caption()
                        .child("画像をコピーしてボードで Ctrl+V を押すと、直接貼れます"),
                )
                .into_any_element();
        }
        let inner = (viewport.width.as_f32() - 32.).min(Self::WIDTH) - 48. - 14.;
        let columns = ((inner + GAP) / 220.).floor().max(2.);
        let width = ((inner - GAP * (columns - 1.)) / columns).floor();
        let columns = columns as usize;
        let list = uniform_list(
            "shots",
            count.div_ceil(columns),
            cx.processor(move |this, rows: Range<usize>, _, cx| {
                rows.map(|row| {
                    let cells = row * columns..(row + 1) * columns;
                    div()
                        .flex()
                        .gap(px(GAP))
                        .pb(px(GAP))
                        .children(cells.filter_map(|ix| this.render_shot(ix, width, cx)))
                })
                .collect::<Vec<_>>()
            }),
        );
        div()
            .relative()
            .h(px(height))
            .child(list.track_scroll(&self.list).size_full())
            .child(self.scroll.driver())
            .child(scrollbar("shots", &self.scroll))
            .into_any_element()
    }
}
