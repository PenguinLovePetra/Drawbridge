//! 貼った写真を、元の大きさの画像で大きく見る。

use gpui::{
    AnimationExt as _, Bounds, Context, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window,
    black, div, img, point, px, retain_all, size, white,
};

use super::{BoardView, mix};
use crate::domain::Scrap;
use crate::ui::TITLE_BAR_HEIGHT;
use crate::ui::components::motion::entrance;
use crate::ui::components::{TestId as _, h_flex};
use crate::ui::page_left;
use crate::ui::theme::TextRamp as _;

/// 写真の下の、説明を書く所。
const FOOT: f32 = 64.;

impl BoardView {
    /// 貼った順で、隣の写真に移る。
    pub(super) fn view_next(&mut self, step: isize, cx: &mut Context<Self>) {
        let pieces = self.wall.pieces.iter().map(|piece| &piece.pinned);
        let photos = pieces.filter(|pinned| matches!(pinned.scrap, Scrap::Photo { .. }));
        let mut photos: Vec<i64> = photos.map(|pinned| pinned.id).collect();
        // 手前と奥の順は、見ている間に変わらなくても分かりにくい。
        photos.sort_unstable();
        let place = photos.iter().position(|&id| Some(id) == self.viewing);
        if let Some(place) = place {
            let next = (place as isize + step).rem_euclid(photos.len() as isize);
            self.viewing = Some(photos[next as usize]);
            cx.notify();
        }
    }

    pub(super) fn render_viewer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let piece = self.wall.piece(self.viewing?)?;
        let Scrap::Photo { picture, caption } = &piece.pinned.scrap else {
            return None;
        };
        let (left, viewport) = (px(page_left(window)), window.viewport_size());
        let room = Bounds::new(
            point(px(32.), px(TITLE_BAR_HEIGHT)),
            size(
                viewport.width - left - px(64.),
                viewport.height - px(TITLE_BAR_HEIGHT + FOOT),
            ),
        );
        let width = room.size.width.min(room.size.height / picture.ratio);
        let full = Bounds::centered_at(room.center(), size(width, width * picture.ratio));
        // 貼ってある所から、手前に飛び出してくる。
        let view = self.view();
        let pin = view.to_screen(self.area, piece.pinned.spot) - point(left, px(0.));
        let across = px(piece.sheet.width * view.zoom());
        let small = size(across, across * picture.ratio);
        let from = Bounds::new(pin - point(across / 2., px(0.)), small);
        let id = piece.pinned.id as u64;
        let layer = |path| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .rounded(px(4.))
                .object_fit(ObjectFit::Fill)
        };
        let photo = div()
            .absolute()
            // 大きいほうを読む間は、小さいほうを見せておく。
            .child(layer(picture.small.clone()))
            .child(layer(picture.file.clone()))
            .with_animation(("photo", id), entrance(300), move |this, t| {
                let place = mix(from, full, t);
                this.left(place.left())
                    .top(place.top())
                    .w(place.size.width)
                    .h(place.size.height)
            });
        Some(
            div()
                // 大きい画像は場所を取るので、閉じたら手放す。
                .image_cache(retain_all("viewer-pictures"))
                .id("viewer")
                .test_id("viewer")
                .absolute()
                .inset_0()
                .occlude()
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.viewing = None;
                    cx.notify();
                }))
                .child(div().absolute().inset_0().with_animation(
                    "viewer-in",
                    entrance(240),
                    |this, t| this.bg(black().opacity(0.82 * t)),
                ))
                .child(photo)
                .child(
                    h_flex()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(FOOT))
                        .px_8()
                        .justify_center()
                        .body_strong()
                        .text_color(white())
                        .child(div().truncate().child(caption.clone())),
                ),
        )
    }
}
