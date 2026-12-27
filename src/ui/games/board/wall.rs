//! 貼ってあるもの全体。詳細の小さな見本と、開いたボードの両方で使う。

use std::sync::Arc;

use gpui::{
    App, Bounds, BoxShadow, Pixels, Point, RenderImage, Window, black, fill, point, px, size,
    transparent_black,
};

use super::camera::Extent;
use super::sheet::Sheet;
use crate::domain::{Board, Pinned, Spot, Yarn};
use crate::ui::theme::theme;

pub struct Piece {
    pub pinned: Pinned,
    pub sheet: Sheet,
}

impl Piece {
    fn extent(&self) -> Extent {
        let Spot { x, y } = self.pinned.spot;
        let Extent { min, max } = self.sheet.extent();
        Extent {
            min: min.shifted(x, y),
            max: max.shifted(x, y),
        }
    }
}

#[derive(Default)]
pub struct Wall {
    /// 奥にあるものから順に並ぶ。
    pub pieces: Vec<Piece>,
    pub yarns: Vec<Yarn>,
}

impl Wall {
    pub fn new(board: Board) -> Wall {
        let pieces = board.items.into_iter().map(|pinned| Piece {
            sheet: Sheet::of(&pinned),
            pinned,
        });
        Wall {
            pieces: pieces.collect(),
            yarns: board.yarns,
        }
    }

    pub fn piece(&self, id: i64) -> Option<&Piece> {
        self.pieces.iter().find(|piece| piece.pinned.id == id)
    }

    /// `spot` にあるもののうち、いちばん手前。
    pub fn at(&self, spot: Spot) -> Option<i64> {
        let covers = |piece: &&Piece| {
            let Extent { min, max } = piece.extent();
            (min.x..=max.x).contains(&spot.x) && (min.y..=max.y).contains(&spot.y)
        };
        Some(self.pieces.iter().rev().find(covers)?.pinned.id)
    }

    pub fn extent(&self) -> Option<Extent> {
        self.pieces.iter().map(Piece::extent).reduce(Extent::join)
    }

    /// 動かす。手前にも持ってくる。
    pub fn carry(&mut self, id: i64, spot: Spot) {
        if let Some(ix) = self.pieces.iter().position(|piece| piece.pinned.id == id) {
            let mut piece = self.pieces.remove(ix);
            piece.pinned.spot = spot;
            self.pieces.push(piece);
        }
    }

    /// 紐と、その両端のピンの場所。
    pub fn ends(&self) -> impl Iterator<Item = (Yarn, Spot, Spot)> {
        self.yarns.iter().filter_map(|&yarn| {
            let spot = |id| Some(self.piece(id)?.pinned.spot);
            Some((yarn, spot(yarn.from)?, spot(yarn.to)?))
        })
    }

    pub fn is_tied(&self, id: i64) -> bool {
        self.yarns.iter().any(|yarn| yarn.holds(id))
    }
}

/// 紙を1枚描く。`at` はピンの場所で、`lift` は0から1の、持ち上がり具合。
pub fn paint_sheet(
    image: Arc<RenderImage>,
    sheet: &Sheet,
    at: Point<Pixels>,
    zoom: f32,
    lift: f32,
    window: &mut Window,
) {
    let scale = zoom * (1. + 0.035 * lift);
    let at = at - point(px(0.), px(5. * lift * zoom));
    let place = |spot: Spot| at + point(px(spot.x * scale), px(spot.y * scale));
    let Extent { min, max } = sheet.extent();
    let paper = Bounds::from_corners(place(min), place(max));
    let shadow = |down: f32, blur: f32, ink: f32| {
        let offset = px(down * 0.4 * zoom);
        BoxShadow::new(offset, px(down * zoom), black().opacity(ink)).blur_radius(px(blur * zoom))
    };
    window.paint_drop_shadows(
        paper,
        px(2. * zoom).into(),
        &[
            shadow(2., 4., 0.3),
            shadow(6. + 16. * lift, 13. + 22. * lift, 0.32),
        ],
    );
    let canvas = sheet.canvas();
    let bounds = Bounds::new(
        place(Spot::new(-canvas.pin.0, -canvas.pin.1)),
        size(px(canvas.width * scale), px(canvas.height * scale)),
    );
    // 失敗するのは描画の仕組みが画像を受け取れないときだけで、影だけが残る。
    let _ = window.paint_image(bounds, bounds, px(0.).into(), image, 0, false);
}

/// 額縁。コルクの四角い角を、丸い角の下に隠す。
pub fn paint_frame(area: Bounds<Pixels>, width: f32, radius: f32, window: &mut Window, cx: &App) {
    let theme = theme(cx);
    let inner = area.dilate(px(-width));
    let inset = |down: f32, blur: f32, ink: f32| {
        BoxShadow::new(px(0.), px(down), black().opacity(ink))
            .blur_radius(px(blur))
            .inset()
    };
    let inner_radius = px((radius - width).max(2.));
    window.paint_inset_shadows(
        inner,
        inner_radius.into(),
        &[inset(1., 3., 0.4), inset(4., 14., 0.3)],
    );
    let mut frame = fill(area, transparent_black())
        .corner_radii(px(radius))
        .border_widths(px(width));
    frame.border_color = theme.card;
    window.paint_quad(frame);
}
