//! 詳細に置く、ボードの小さな見本。押すと、そこからボードが広がる。

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, Role, Size, StatefulInteractiveElement as _, Styled as _,
    Window, black, canvas, div, px, white,
};

use super::Stage;
use super::camera::View;
use super::ground::{frame_width, inside_frame, paint_frame, paint_ground};
use super::sheet::Sheets;
use super::wall::{Piece, Wall, paint_sheet};
use super::yarn::{Curve, paint_pin};
use crate::app::Library;
use crate::domain::{Board, Subject};
use crate::ui::components::{Anchor, TestId as _, h_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{BoardLook, TextRamp as _, theme};

pub struct BoardMini {
    library: Entity<Library>,
    stage: Entity<Stage>,
    subject: Subject,
    wall: Wall,
    sheets: Entity<Sheets>,
    place: Anchor,
}

impl BoardMini {
    pub fn new(
        library: Entity<Library>,
        stage: &Entity<Stage>,
        subject: Subject,
        cx: &mut Context<Self>,
    ) -> BoardMini {
        let sheets = cx.new(Sheets::new);
        cx.observe(&library, |this, _, cx| this.reload(cx)).detach();
        cx.observe(&sheets, |_, _, cx| cx.notify()).detach();
        let mut mini = BoardMini {
            library,
            stage: stage.clone(),
            subject,
            wall: Wall::new(Board::default(), theme(cx).style.board),
            sheets,
            place: Anchor::default(),
        };
        mini.reload(cx);
        mini
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let subject = self.subject;
        let board = self
            .library
            .update(cx, |library, cx| library.board(subject, cx));
        if let Some(board) = board {
            self.wall = Wall::new(board, theme(cx).style.board);
            let wall = &self.wall;
            self.sheets.update(cx, |sheets, cx| {
                sheets.retain(|id| wall.piece(id).is_some(), cx);
            });
        }
        cx.notify();
    }

    fn paint(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let theme = theme(cx);
        let (look, radius) = (theme.style.board, theme.radius.cover);
        self.wall.dress(look);
        let view = mini_view(&self.wall, area.size);
        let (zoom, place) = (view.zoom(), |spot| view.to_screen(area, spot));
        paint_ground(area, radius, view, None, window, cx);
        let density = zoom * window.scale_factor();
        let tie = |window: &mut Window| {
            for (_, from, to) in self.wall.ends() {
                Curve::at_rest(from, to, look).paint(place, zoom, false, look, window);
            }
        };
        inside_frame(area, radius, window, |window| {
            if look == BoardLook::Panel {
                tie(window);
            }
            for piece in &self.wall.pieces {
                let image = self.sheets.update(cx, |sheets, cx| {
                    sheets.show(piece.pinned.id, &piece.sheet, density, cx)
                });
                if let Some(image) = image {
                    paint_sheet(
                        image,
                        &piece.sheet,
                        place(piece.pinned.spot),
                        zoom,
                        0.,
                        window,
                    );
                }
            }
            if look == BoardLook::Paper {
                tie(window);
            }
            for Piece { pinned, .. } in &self.wall.pieces {
                let tied = self.wall.is_tied(pinned.id);
                paint_pin(
                    place(pinned.spot),
                    &pinned.scrap,
                    zoom,
                    tied,
                    false,
                    look,
                    window,
                );
            }
        });
        paint_frame(area, radius, window, cx);
    }
}

/// 貼ってあるものが、すべて入る見方。ボードを開くときと閉じるときも、ここから動き始める。
pub fn mini_view(wall: &Wall, size: Size<Pixels>) -> View {
    View::around(wall.extent(), size, 20., (0.04, 0.5))
}

impl Render for BoardMini {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.paint(area, window, cx));
        };
        let theme = theme(cx);
        let radius = theme.radius.cover;
        let edge = frame_width(radius) + 8.;
        let (ring, hover) = (theme.focus_ring(), theme.shadow(26.));
        let label = h_flex()
            .absolute()
            .left(px(edge))
            .bottom(px(edge))
            .gap(px(5.))
            .pl(px(7.))
            .pr(px(9.))
            .h(px(24.))
            .rounded(px(theme.radius.control.min(12.)))
            .bg(black().opacity(0.62))
            .caption()
            .text_color(white())
            .child(icon(Icon::Pin, 14.).text_color(white()))
            .child("ボード");
        div()
            .id("open-board")
            .test_id("open-board")
            .role(Role::Button)
            .aria_label("ボードを開く")
            .tab_index(0)
            .cursor_pointer()
            .relative()
            .size_full()
            .rounded(px(radius))
            .shadow(theme.shadow(12.))
            .hover(move |style| style.shadow(hover))
            .child(self.place.marker())
            .child(
                // 端からはみ出す紙を、枠の中で切る。
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(canvas(|_, _, _| {}, paint).size_full()),
            )
            .child(label)
            .focus_visible(move |style| style.shadow(ring))
            .on_click(cx.listener(|this, _, window, cx| {
                let (subject, home) = (this.subject, this.place.clone());
                this.stage
                    .update(cx, |stage, cx| stage.open(subject, home, window, cx));
            }))
    }
}
