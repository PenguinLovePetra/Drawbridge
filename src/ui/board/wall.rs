//! 貼ってあるもの全体。詳細の小さな見本と、開いたボードの両方で使う。

use std::sync::Arc;

use gpui::{App, Bounds, BoxShadow, Pixels, Point, RenderImage, Window, black, point, px, size};

use super::camera::Extent;
use super::sheet::Sheet;
use crate::domain::{Board, Pinned, Spot, Yarn};
use crate::ui::components::glass::Pane;
use crate::ui::theme::BoardLook;

pub struct Piece {
    pub pinned: Pinned,
    pub sheet: Sheet,
}

impl Piece {
    pub fn extent(&self) -> Extent {
        let Spot { x, y } = self.pinned.spot;
        let Extent { min, max } = self.sheet.extent();
        Extent {
            min: min.shifted(x, y),
            max: max.shifted(x, y),
        }
    }
}

pub struct Wall {
    look: BoardLook,
    /// 奥にあるものから順に並ぶ。
    pub pieces: Vec<Piece>,
    pub yarns: Vec<Yarn>,
}

impl Wall {
    pub fn new(board: Board, look: BoardLook) -> Wall {
        let pieces = board.items.into_iter().map(|pinned| Piece {
            sheet: Sheet::of(&pinned, look),
            pinned,
        });
        Wall {
            look,
            pieces: pieces.collect(),
            yarns: board.yarns,
        }
    }

    pub fn look(&self) -> BoardLook {
        self.look
    }

    /// スタイルが変わっていたら、紙を作り直す。
    pub fn dress(&mut self, look: BoardLook) {
        if self.look != look {
            self.look = look;
            for piece in &mut self.pieces {
                piece.sheet = Sheet::of(&piece.pinned, look);
            }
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

    /// `spot` か、そこから `reach` までの所にあるもの。
    pub fn around(&self, spot: Spot, reach: f32) -> Option<i64> {
        let near = |piece: &&Piece| {
            let Extent { min, max } = piece.extent();
            (min.x - reach..=max.x + reach).contains(&spot.x)
                && (min.y - reach..=max.y + reach).contains(&spot.y)
        };
        let near = || Some(self.pieces.iter().rev().find(near)?.pinned.id);
        self.at(spot).or_else(near)
    }

    /// 線の先が指しているもの。札では、縁の外にある口も含む。
    pub fn aimed(&self, spot: Spot) -> Option<i64> {
        match self.look {
            BoardLook::Paper => self.at(spot),
            BoardLook::Panel | BoardLook::Glass => self.around(spot, 24.),
        }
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

    pub fn extents(&self) -> Vec<Extent> {
        self.pieces.iter().map(Piece::extent).collect()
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
    cx: &mut App,
) {
    let scale = zoom * (1. + 0.035 * lift);
    let at = at - point(px(0.), px(5. * lift * zoom));
    let place = |spot: Spot| at + point(px(spot.x * scale), px(spot.y * scale));
    let Extent { min, max } = sheet.extent();
    let paper = Bounds::from_corners(place(min), place(max));
    let glass = sheet.look == BoardLook::Glass;
    let shadow = |down: f32, blur: f32, ink: f32| {
        let offset = px(down * 0.4 * zoom);
        BoxShadow::new(offset, px(down * zoom), black().opacity(ink)).blur_radius(px(blur * zoom))
    };
    let shadows = [
        shadow(2., 4., 0.2),
        shadow(6. + 16. * lift, 13. + 22. * lift, 0.24),
    ];
    if !glass {
        window.paint_drop_shadows(paper, px(sheet.radius() * scale).into(), &shadows);
    }
    let canvas = sheet.canvas();
    let bounds = Bounds::new(
        place(Spot::new(-canvas.pin.0, -canvas.pin.1)),
        size(px(canvas.width * scale), px(canvas.height * scale)),
    );
    if glass {
        let pane = Pane::at(16. + 12. * lift).scaled(zoom.min(1.6));
        pane.paint(paper, sheet.radius() * scale, window, cx);
    }
    // 失敗するのは描画の仕組みが画像を受け取れないときだけで、影だけが残る。
    let _ = window.paint_image(bounds, bounds, px(0.).into(), image, 0, false);
}
