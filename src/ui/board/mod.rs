//! ゲームやアニメに1枚ずつあるボード。写真、リンク、メモを貼り、ピンとピンを紐で結ぶ。

mod camera;
mod ground;
mod mini;
mod route;
mod sheet;
mod shots;
mod stage;
#[cfg(test)]
mod tests;
mod viewer;
mod wall;
mod write;
mod yarn;

pub use mini::BoardMini;
pub use stage::Stage;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle,
    Div, Entity, ExternalPaths, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    PathPromptOptions, Pixels, Point, Render, Role, ScrollDelta, ScrollEvent, SharedString, Size,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, canvas, div, point,
    prelude::FluentBuilder as _, px, size,
};

use self::camera::{Extent, View};
use self::ground::{frame_width, inside_frame, paint_frame, paint_ground};
use self::mini::mini_view;
use self::route::Side;
use self::sheet::Sheets;
use self::shots::open_shots;
use self::wall::{Piece, Wall, paint_sheet};
use self::write::{Writing, open_writing};
use self::yarn::{Curve, Lines, paint_pin, paint_port, thread_name};
use crate::app::{Library, PictureSource};
use crate::domain::{Board, Pinned, Scrap, Spot, Subject, Yarn};
use crate::ui::components::glass;
use crate::ui::components::layers::{has_modal, open_menu, show_toast};
use crate::ui::components::motion::{FLIGHT, ease_out};
use crate::ui::components::{
    Anchor, Button, ButtonKind, MenuItem, PAGE_TOP, Severity, TestId as _, Toast, h_flex,
    page_header, surface, tooltip, v_flex,
};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{BoardLook, TextRamp as _, theme};
use crate::ui::{PAGE_MARGIN, is_picture, page_left};

/// これより短い動きは、つかんだのではなく、押しただけとみなす。
const SLOP: f32 = 4.;
/// 紐の近くだとみなす、画面での距離。
const NEAR: f32 = 8.;
/// 開いたときの拡大率。小さすぎて読めないものや、大きすぎるものにしない。
const FIRST_ZOOM: (f32, f32) = (0.45, 1.);
/// 「全体を見る」の拡大率。
const WHOLE_ZOOM: (f32, f32) = (0.2, 1.);
const ZOOM_STEP: f32 = 1.35;

/// マウスでつかんでいるもの。
enum Grab {
    /// 地。つかんだときに見ていた所を覚えておく。
    Ground(Spot),
    /// 紙。つかんだ所からピンまでの、ボードの上でのずれ。
    Piece { id: i64, x: f32, y: f32 },
    /// ピンから伸ばしている紐。
    Yarn,
}

/// 見本から広がる、または見本へ戻る途中。
struct Passage {
    started: Instant,
    closing: bool,
}

pub struct BoardView {
    library: Entity<Library>,
    stage: WeakEntity<Stage>,
    subject: Subject,
    wall: Wall,
    sheets: Entity<Sheets>,
    lines: Lines,
    /// 紙の持ち上がり具合。
    lifts: HashMap<i64, f32>,
    /// いまの見方と、向かっている見方。描いてみるまでは、広さが分からない。
    camera: Option<(View, View)>,
    advanced_at: Instant,
    /// 詳細にある見本の場所。
    home: Anchor,
    passage: Option<Passage>,
    /// ウィンドウの中での、ボードの場所。
    area: Bounds<Pixels>,
    pointer: Point<Pixels>,
    grab: Option<Grab>,
    pressed_at: Point<Pixels>,
    moved: bool,
    /// いまの押下は紐を結ぶのに使ったので、紙は開かない。
    used: bool,
    /// 紐を伸ばし始めたものと、その口。
    tying: Option<(i64, Option<Side>)>,
    hovered: Option<i64>,
    hovered_pin: Option<(i64, Option<Side>)>,
    /// マウスの近くにある札。つなぐ口を見せる。
    near: Option<i64>,
    hovered_yarn: Option<Yarn>,
    /// 大きく見ている写真。
    viewing: Option<i64>,
    focus: FocusHandle,
}

impl BoardView {
    pub fn new(
        library: Entity<Library>,
        stage: WeakEntity<Stage>,
        subject: Subject,
        home: Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> BoardView {
        let sheets = cx.new(Sheets::new);
        cx.observe(&library, |this, _, cx| this.reload(cx)).detach();
        cx.observe(&sheets, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let passage = (!cx.reduce_motion()).then(|| Passage {
            started: Instant::now(),
            closing: false,
        });
        let mut view = BoardView {
            library,
            stage,
            subject,
            wall: Wall::new(Board::default(), theme(cx).style.board),
            sheets,
            lines: Lines::default(),
            lifts: HashMap::new(),
            camera: None,
            advanced_at: Instant::now(),
            home,
            passage,
            area: Bounds::default(),
            pointer: Point::default(),
            grab: None,
            pressed_at: Point::default(),
            moved: false,
            used: false,
            tying: None,
            hovered: None,
            hovered_pin: None,
            near: None,
            hovered_yarn: None,
            viewing: None,
            focus,
        };
        view.reload(cx);
        view.lines.settle(&view.wall);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let subject = self.subject;
        let board = self
            .library
            .update(cx, |library, cx| library.board(subject, cx));
        if let Some(board) = board {
            // つかんで動かしている間に読み直しても、手から離れないようにする。
            let held = match self.grab {
                Some(Grab::Piece { id, .. }) if self.moved => self.wall.piece(id),
                _ => None,
            };
            let held = held.map(|piece| (piece.pinned.id, piece.pinned.spot));
            self.wall = Wall::new(board, self.wall.look());
            if let Some((id, spot)) = held {
                self.wall.carry(id, spot);
            }
            let wall = &self.wall;
            let gone = |id: Option<i64>| id.filter(|&id| wall.piece(id).is_some());
            let port = |port: Option<(i64, Option<Side>)>| {
                port.filter(|&(id, _)| gone(Some(id)).is_some())
            };
            (self.tying, self.hovered_pin) = (port(self.tying), port(self.hovered_pin));
            self.viewing = gone(self.viewing);
            (self.hovered, self.near) = (gone(self.hovered), gone(self.near));
            self.hovered_yarn = self.hovered_yarn.filter(|yarn| wall.yarns.contains(yarn));
            self.lifts.retain(|&id, _| wall.piece(id).is_some());
            self.sheets.update(cx, |sheets, cx| {
                sheets.retain(|id| wall.piece(id).is_some(), cx);
            });
        }
        cx.notify();
    }

    /// 広がり終わって、下のページが見えなくなった。
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        self.passage.take_if(|passage| !passage.closing);
        cx.notify();
    }

    /// どれだけ広がったか。見本の大きさなら0、広がりきると1。
    pub fn shown(&self, window: &Window) -> f32 {
        let full = board_area(window);
        match self.home.bounds() {
            home if home.is_empty() || self.is_settled() => 1.,
            home => (self.area.size.width - home.size.width) / (full.size.width - home.size.width),
        }
    }

    pub fn is_settled(&self) -> bool {
        self.passage.is_none()
    }

    /// 見本へ縮み始める。
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.viewing = None;
        self.passage = Some(Passage {
            started: Instant::now(),
            closing: true,
        });
        cx.notify();
    }

    /// ボードの中で1つ戻れたら `true`。
    pub fn step_back(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.viewing.take().is_some() || self.tying.take().is_some()
    }

    fn view(&self) -> View {
        self.camera.map_or_else(
            || View::around(None, self.area.size, 0., FIRST_ZOOM),
            |(now, _)| now,
        )
    }

    fn spot_at(&self, at: Point<Pixels>) -> Spot {
        self.view().to_board(self.area, at)
    }

    /// 新しく貼る場所。マウスがボードの上にあれば、そこにする。
    fn spot_to_pin(&self) -> Spot {
        match self.area.dilate(px(-60.)).contains(&self.pointer) {
            true => self.spot_at(self.pointer),
            false => self.view().center,
        }
    }

    fn look(&mut self, goal: View, cx: &mut Context<Self>) {
        let goal = goal.kept_near(self.wall.extent(), self.area.size);
        if let Some((_, known)) = &mut self.camera {
            *known = goal;
        }
        cx.notify();
    }

    fn zoom(&mut self, at: Point<Pixels>, by: f32, cx: &mut Context<Self>) {
        if let Some((_, goal)) = self.camera {
            self.look(goal.zoomed(self.area, at, by), cx);
        }
    }

    fn look_at_whole(&mut self, cx: &mut Context<Self>) {
        let whole = View::around(self.wall.extent(), self.area.size, 48., WHOLE_ZOOM);
        self.look(whole, cx);
    }

    // ---- 時間を進める ----

    /// まだ動いていれば `true`。
    fn advance(&mut self, full: Bounds<Pixels>, still: bool) -> bool {
        let now = Instant::now();
        // 止まっていた間の分まで進めると、動き始めで飛ぶ。
        let elapsed = now
            .duration_since(self.advanced_at)
            .as_secs_f32()
            .min(0.034);
        self.advanced_at = now;
        let mut moving = false;

        let home = self.home.bounds();
        let share = self.passage.as_ref().map_or(1., |passage| {
            let time = passage.started.elapsed().as_secs_f32() * 1000. / FLIGHT as f32;
            let share = ease_out(time.min(1.));
            if passage.closing { 1. - share } else { share }
        });
        moving |= self.passage.is_some();
        let resized = self.passage.is_none() && self.area.size != full.size;
        self.area = match home.is_empty() {
            true => full,
            false => mix(home, full, share),
        };
        let small = mini_view(&self.wall, home.size);
        let (current, goal) = self.camera.get_or_insert_with(|| {
            let first = View::around(self.wall.extent(), full.size, 60., FIRST_ZOOM);
            let from = if self.passage.is_some() { small } else { first };
            (from, first)
        });
        if self.passage.as_ref().is_some_and(|passage| passage.closing) {
            *goal = small;
        }
        let share = 1. - (-elapsed * 15.).exp();
        *current = match still || current.is_near(*goal) || resized {
            true => *goal,
            false => {
                moving = true;
                current.toward(*goal, share)
            }
        };

        for piece in &self.wall.pieces {
            let id = piece.pinned.id;
            let held = matches!(self.grab, Some(Grab::Piece { id: held, .. }) if held == id);
            let aimed = self.tying.is_some_and(|(from, _)| from != id) && self.hovered == Some(id);
            let goal = match (held && self.moved, self.hovered == Some(id)) {
                (true, _) => 1.,
                (false, true) if aimed => 0.6,
                (false, true) => 0.3,
                (false, false) => 0.,
            };
            let lift = self.lifts.entry(id).or_default();
            if still || (*lift - goal).abs() < 0.01 {
                *lift = goal;
            } else {
                *lift += (goal - *lift) * share;
                moving = true;
            }
        }
        moving | self.lines.advance(&self.wall, elapsed, still)
    }

    // ---- マウス ----

    fn press_ground(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.press(event.position);
        if self.tying.take().is_some() {
            return cx.notify();
        }
        if event.click_count == 2 {
            let spot = self.spot_at(event.position);
            return self.write(Writing::Note(spot), window, cx);
        }
        self.grab = Some(Grab::Ground(self.view().center));
        cx.notify();
    }

    fn press(&mut self, at: Point<Pixels>) {
        (self.pointer, self.pressed_at) = (at, at);
        (self.moved, self.used, self.grab) = (false, false, None);
    }

    fn press_piece(&mut self, id: i64, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.press(event.position);
        if self.tying.is_some() {
            return self.finish_yarn(id, cx);
        }
        let Some(piece) = self.wall.piece(id) else {
            return;
        };
        let (pin, at) = (piece.pinned.spot, self.spot_at(event.position));
        self.grab = Some(Grab::Piece {
            id,
            x: pin.x - at.x,
            y: pin.y - at.y,
        });
        cx.notify();
    }

    fn press_pin(
        &mut self,
        id: i64,
        side: Option<Side>,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.press(event.position);
        if self.tying.is_some() {
            return self.finish_yarn(id, cx);
        }
        self.start_yarn(id, side, cx);
        self.grab = Some(Grab::Yarn);
    }

    fn start_yarn(&mut self, id: i64, side: Option<Side>, cx: &mut Context<Self>) {
        self.tying = Some((id, side));
        self.hovered_yarn = None;
        cx.notify();
    }

    fn finish_yarn(&mut self, to: i64, cx: &mut Context<Self>) {
        self.used = true;
        let yarn = self.tying.take().and_then(|(from, _)| Yarn::new(from, to));
        if let Some(yarn) = yarn {
            self.library.update(cx, |library, cx| library.tie(yarn, cx));
        }
        cx.notify();
    }

    fn on_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.pointer = event.position;
        if self.viewing.is_some() || !self.is_settled() {
            return;
        }
        // ウィンドウの外で放されることもある。
        if self.grab.is_some() && event.pressed_button != Some(MouseButton::Left) {
            return self.release(cx);
        }
        let from = event.position - self.pressed_at;
        if self.grab.is_some() && from.x.as_f32().hypot(from.y.as_f32()) > SLOP {
            self.moved = true;
        }
        match self.grab {
            Some(Grab::Ground(center)) if self.moved => {
                let span = self.view().span;
                let center = center.shifted(-from.x.as_f32() * span, -from.y.as_f32() * span);
                let view = View { center, span };
                let view = view.kept_near(self.wall.extent(), self.area.size);
                self.camera = Some((view, view));
                cx.notify();
            }
            Some(Grab::Piece { id, x, y }) if self.moved => {
                let spot = self.spot_at(event.position).shifted(x, y);
                self.wall.carry(id, spot);
                cx.notify();
            }
            Some(_) => {}
            None => self.look_for_yarn(cx),
        }
        self.look_for_ports(cx);
        // 地の点が、マウスを追いかける。
        let follows = self.wall.look() != BoardLook::Panel && !cx.reduce_motion();
        if self.tying.is_some() || follows {
            cx.notify();
        }
    }

    fn look_for_yarn(&mut self, cx: &mut Context<Self>) {
        let free = self.tying.is_none() && self.hovered_pin.is_none() && !has_modal(cx);
        let inside = free && self.area.dilate(px(-8.)).contains(&self.pointer);
        let (view, spot) = (self.view(), self.spot_at(self.pointer));
        let near = |(yarn, curve, _): (Yarn, &Curve, f32)| {
            // 真ん中のボタンへ、離れずにたどり着けるようにする。
            let button = curve.middle();
            let at_button = (button.x - spot.x).hypot(button.y - spot.y) * view.zoom() < 24.;
            let held = self.hovered_yarn == Some(yarn) && at_button;
            let distance = curve.distance(spot) * view.zoom();
            (held || distance < NEAR).then_some((yarn, if held { 0. } else { distance }))
        };
        let found = self.lines.iter(&self.wall).filter_map(near);
        let found = found.min_by(|a, b| a.1.total_cmp(&b.1));
        let found = found.filter(|_| inside).map(|(yarn, _)| yarn);
        if found != self.hovered_yarn {
            self.hovered_yarn = found;
            cx.notify();
        }
    }

    /// 口は札の少し外にあるので、そこへ向かう間も見せておく。
    fn look_for_ports(&mut self, cx: &mut Context<Self>) {
        const REACH: f32 = 34.;
        let spot = self.spot_at(self.pointer);
        let near = self.wall.around(spot, REACH);
        if self.wall.look() != BoardLook::Paper && near != self.near {
            self.near = near;
            cx.notify();
        }
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        match self.grab.take() {
            Some(Grab::Piece { id, .. }) if self.moved => {
                if let Some(spot) = self.wall.piece(id).map(|piece| piece.pinned.spot) {
                    self.library
                        .update(cx, |library, cx| library.move_pinned(id, spot, cx));
                }
            }
            // ピンを押しただけなら、次に押したものと結ぶ。
            Some(Grab::Yarn) if self.moved => match self.wall.aimed(self.spot_at(self.pointer)) {
                Some(to) => self.finish_yarn(to, cx),
                None => self.tying = None,
            },
            _ => {}
        }
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let zooming = event.modifiers.control;
        match event.delta {
            ScrollDelta::Lines(lines) => {
                let turned = if lines.y == 0. { lines.x } else { lines.y };
                self.zoom(event.position, 1.13_f32.powf(turned), cx);
            }
            // タッチパッドでは、2本の指で動かし、つまんで拡大する。
            ScrollDelta::Pixels(moved) if zooming => {
                self.zoom(event.position, (moved.y.as_f32() * 0.01).exp(), cx);
            }
            ScrollDelta::Pixels(moved) => {
                if let Some((_, goal)) = self.camera {
                    let (x, y) = (moved.x.as_f32() * goal.span, moved.y.as_f32() * goal.span);
                    let center = goal.center.shifted(-x, -y);
                    self.look(View { center, ..goal }, cx);
                }
            }
        }
    }

    // ---- 貼る ----

    fn write(&mut self, writing: Writing, window: &mut Window, cx: &mut Context<Self>) {
        self.grab = None;
        let (library, subject) = (self.library.clone(), self.subject);
        window.defer(cx, move |window, cx| {
            open_writing(library, subject, writing, window, cx);
        });
    }

    fn pin_files(&mut self, near: Spot, paths: &[PathBuf], cx: &mut Context<Self>) {
        let pictures = paths.iter().filter(|path| is_picture(path));
        let sources: Vec<_> = pictures.cloned().map(PictureSource::File).collect();
        if sources.is_empty() {
            let toast = Toast::new(Severity::Info, "貼れるのは画像のファイルです");
            return show_toast(toast, cx);
        }
        self.pin_pictures(near, sources, cx);
    }

    fn pin_pictures(&self, near: Spot, sources: Vec<PictureSource>, cx: &mut Context<Self>) {
        let subject = self.subject;
        self.library.update(cx, |library, cx| {
            library.pin_pictures(subject, near, sources, cx)
        });
    }

    fn paste(&mut self, near: Spot, cx: &mut Context<Self>) {
        let entries = cx.read_from_clipboard().map(ClipboardItem::into_entries);
        let entries: Vec<ClipboardEntry> = entries.into_iter().flatten().collect();
        let files = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
            _ => None,
        });
        if let Some(files) = files {
            return self.pin_files(near, &files, cx);
        }
        let text = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::String(text) if !text.text().trim().is_empty() => Some(text.text()),
            _ => None,
        });
        if let Some(text) = text {
            let (subject, text) = (self.subject, text.clone());
            return self
                .library
                .update(cx, |library, cx| library.pin_text(subject, near, &text, cx));
        }
        let picture = entries.into_iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(PictureSource::Bytes(image.bytes)),
            _ => None,
        });
        match picture {
            Some(picture) => self.pin_pictures(near, vec![picture], cx),
            None => show_toast(
                Toast::new(Severity::Info, "クリップボードに貼れるものがありません"),
                cx,
            ),
        }
    }

    fn choose_files(&mut self, near: Spot, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update(cx, |this, cx| this.pin_files(near, &paths, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn open_pin_menu(
        &self,
        near: Spot,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity();
        let item = |label, glyph, run: fn(&mut Self, Spot, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            MenuItem::new(label)
                .icon(glyph)
                .on_click(move |window, cx| {
                    view.update(cx, |this, cx| run(this, near, window, cx));
                })
        };
        let items = vec![
            item(
                "スクリーンショット",
                Icon::Images,
                |this, near, window, cx| {
                    open_shots(this.library.clone(), this.subject, near, window, cx);
                },
            ),
            item(
                "画像のファイル",
                Icon::FolderOpen,
                |this, near, _, cx| {
                    this.choose_files(near, cx);
                },
            ),
            item("リンク", Icon::Link, |this, near, window, cx| {
                this.write(Writing::Link(near), window, cx);
            }),
            item("メモ", Icon::Note, |this, near, window, cx| {
                this.write(Writing::Note(near), window, cx);
            }),
            MenuItem::separator(),
            item("貼り付け", Icon::ClipboardPaste, |this, near, _, cx| {
                this.paste(near, cx);
            })
            .detail("Ctrl+V"),
        ];
        open_menu(anchor, items, window, cx);
    }

    // ---- 貼ってあるもの ----

    fn open(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(piece) = self.wall.piece(id) else {
            return;
        };
        match &piece.pinned.scrap {
            Scrap::Photo { .. } => {
                self.viewing = Some(id);
                self.focus.focus(window, cx);
                cx.notify();
            }
            Scrap::Link { url, .. } => cx.open_url(url),
            Scrap::Note { .. } => {
                self.write(Writing::Rewrite(piece.pinned.clone()), window, cx);
            }
        }
    }

    fn unpin(&mut self, id: i64, cx: &mut Context<Self>) {
        let (library, subject) = (self.library.clone(), self.subject);
        let gone = library.update(cx, |library, cx| library.unpin(subject, id, cx));
        if let Some(gone) = gone {
            let undo = move |_: &mut Window, cx: &mut App| {
                library.update(cx, |library, cx| library.restore_pinned(&gone, cx));
            };
            show_toast(
                Toast::new(Severity::Info, "ボードから外しました").action("元に戻す", undo),
                cx,
            );
        }
    }

    fn untie(&mut self, yarn: Yarn, cx: &mut Context<Self>) {
        self.hovered_yarn = None;
        let thread = thread_name(self.wall.look());
        self.library
            .update(cx, |library, cx| library.untie(yarn, cx));
        let library = self.library.clone();
        let undo = move |_: &mut Window, cx: &mut App| {
            library.update(cx, |library, cx| library.tie(yarn, cx));
        };
        show_toast(
            Toast::new(Severity::Info, format!("{thread}を外しました")).action("元に戻す", undo),
            cx,
        );
    }

    fn open_piece_menu(
        &mut self,
        id: i64,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grab = None;
        let Some(piece) = self.wall.piece(id) else {
            return;
        };
        let (open, open_icon, rewrite) = match &piece.pinned.scrap {
            Scrap::Photo { .. } => ("大きく見る", Icon::Image, Some("写真に書く")),
            Scrap::Link { .. } => ("ブラウザーで開く", Icon::Open, Some("名前を変える")),
            Scrap::Note { .. } => ("書き直す", Icon::Edit, None),
        };
        let url = match &piece.pinned.scrap {
            Scrap::Link { url, .. } => Some(url.clone()),
            _ => None,
        };
        let pinned = piece.pinned.clone();
        let view = cx.entity();
        type Run = Box<dyn Fn(&mut BoardView, &mut Window, &mut Context<BoardView>)>;
        let item = |label: &'static str, glyph: Icon, run: Run| {
            let view = view.clone();
            MenuItem::new(label)
                .icon(glyph)
                .on_click(move |window, cx| view.update(cx, |this, cx| run(this, window, cx)))
        };
        let mut items = vec![item(
            open,
            open_icon,
            Box::new(move |this, window, cx| this.open(id, window, cx)),
        )];
        items.extend(rewrite.map(|label| {
            let run: Run = Box::new(move |this, window, cx| {
                this.write(Writing::Rewrite(pinned.clone()), window, cx);
            });
            item(label, Icon::Edit, run)
        }));
        items.extend(url.map(|url| {
            let run: Run = Box::new(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
            });
            item("URLをコピー", Icon::Copy, run)
        }));
        items.push(item(
            match self.wall.look() {
                BoardLook::Paper => "紐で結ぶ",
                _ => "線で結ぶ",
            },
            Icon::Link,
            Box::new(move |this, _, cx| this.start_yarn(id, None, cx)),
        ));
        items.push(MenuItem::separator());
        items.push(
            item(
                "ボードから外す",
                Icon::Delete,
                Box::new(move |this, _, cx| this.unpin(id, cx)),
            )
            .destructive(),
        );
        open_menu(anchor, items, window, cx);
    }

    // ---- キーボード ----

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.control && keys.key == "v" && self.viewing.is_none() {
            cx.stop_propagation();
            return self.paste(self.spot_to_pin(), cx);
        }
        if keys.modifiers.modified() {
            return;
        }
        let center = self.area.center();
        match (keys.key.as_str(), self.viewing) {
            ("escape", _) => {
                self.step_back(cx);
            }
            ("left" | "up", Some(_)) => self.view_next(-1, cx),
            ("right" | "down", Some(_)) => self.view_next(1, cx),
            (_, Some(_)) => return,
            ("0", _) => self.look_at_whole(cx),
            ("+" | ";" | "=", _) => self.zoom(center, ZOOM_STEP, cx),
            ("-", _) => self.zoom(center, 1. / ZOOM_STEP, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// 選んでいる紙に対するキー。
    fn on_piece_key(
        &mut self,
        id: i64,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        const STEP: f32 = 20.;
        let Some(spot) = self.wall.piece(id).map(|piece| piece.pinned.spot) else {
            return;
        };
        let (x, y) = match event.keystroke.key.as_str() {
            _ if self.viewing.is_some() => return,
            "delete" => {
                cx.stop_propagation();
                return self.unpin(id, cx);
            }
            "f10" if event.keystroke.modifiers.shift => {
                cx.stop_propagation();
                let at = self.view().to_screen(self.area, spot);
                let anchor = Bounds::new(at, Size::default());
                return self.open_piece_menu(id, anchor, window, cx);
            }
            _ if event.keystroke.modifiers.modified() => return,
            "left" => (-STEP, 0.),
            "right" => (STEP, 0.),
            "up" => (0., -STEP),
            "down" => (0., STEP),
            _ => return,
        };
        cx.stop_propagation();
        self.library.update(cx, |library, cx| {
            library.move_pinned(id, spot.shifted(x, y), cx);
        });
    }

    // ---- 描く ----

    /// 端の外にあって、見えない紙か。
    fn is_hidden(&self, extent: Extent, spot: Spot) -> bool {
        let view = self.view();
        let place = |corner: Spot| view.to_screen(self.area, corner.shifted(spot.x, spot.y));
        let paper = Bounds::from_corners(place(extent.min), place(extent.max));
        !paper.dilate(px(40.)).intersects(&self.area)
    }

    fn render_piece(&self, item: &Pinned, extent: Extent, cx: &mut Context<Self>) -> AnyElement {
        let (id, view) = (item.id, self.view());
        let at = view.to_screen(self.area, item.spot) - self.area.origin;
        let scaled = |length: f32| px(length * view.zoom());
        let name = match &item.scrap {
            Scrap::Photo { caption, .. } if caption.is_empty() => "写真",
            Scrap::Photo { caption, .. } => caption,
            Scrap::Link { title, .. } => title,
            Scrap::Note { text, .. } => text,
        };
        let hint = match &item.scrap {
            Scrap::Link { url, .. } => Some(url.clone()),
            _ => None,
        };
        let ring = theme(cx).focus_ring();
        let held = matches!(self.grab, Some(Grab::Piece { id: held, .. }) if held == id);
        div()
            .id(("piece", id as u64))
            .test_id(format!("piece-{id}"))
            .role(Role::Button)
            .aria_label(name.to_owned())
            .tab_index(0)
            .absolute()
            .left(at.x + scaled(extent.min.x))
            .top(at.y + scaled(extent.min.y))
            .w(scaled(extent.max.x - extent.min.x))
            .h(scaled(extent.max.y - extent.min.y))
            .block_mouse_except_scroll()
            .cursor(match held && self.moved {
                true => CursorStyle::ClosedHand,
                false => CursorStyle::PointingHand,
            })
            .focus_visible(move |style| style.shadow(ring))
            .when_some(hint.filter(|_| self.grab.is_none()), |this, hint| {
                this.tooltip(tooltip(hint))
            })
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                match *inside {
                    true => this.hovered = Some(id),
                    false => {
                        this.hovered.take_if(|known| *known == id);
                    }
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, _, cx| this.press_piece(id, event, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let anchor = Bounds::new(event.position, Size::default());
                    this.open_piece_menu(id, anchor, window, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event, window, cx| {
                this.on_piece_key(id, event, window, cx);
            }))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if event.is_keyboard() && this.tying.is_some() {
                        this.finish_yarn(id, cx);
                    } else if event.is_keyboard() || !(this.moved || this.used) {
                        this.open(id, window, cx);
                    }
                }),
            )
            .into_any_element()
    }

    /// 紐を伸ばし始める所。紙ならピン、札なら四辺の口。
    fn render_handles(&self, piece: &Piece, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let item = &piece.pinned;
        if self.wall.look() == BoardLook::Paper {
            return vec![self.render_handle(item.id, None, item.spot, cx)];
        }
        let extent = piece.extent();
        let handle = |side: Side| self.render_handle(item.id, Some(side), side.port(extent), cx);
        Side::ALL.into_iter().map(handle).collect()
    }

    fn render_handle(
        &self,
        id: i64,
        side: Option<Side>,
        spot: Spot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (pin, view) = ((id, side), self.view());
        let at = view.to_screen(self.area, spot) - self.area.origin;
        let name = match side {
            Some(side) => format!("port-{id}-{side:?}"),
            None => format!("pin-{id}"),
        };
        let across = (22. * view.zoom()).clamp(16., 34.);
        div()
            .id(SharedString::from(name.clone()))
            .test_id(name)
            .absolute()
            .left(at.x - px(across / 2.))
            .top(at.y - px(across / 2.))
            .size(px(across))
            .rounded(px(across / 2.))
            .block_mouse_except_scroll()
            .cursor(CursorStyle::Crosshair)
            .when(self.tying.is_none(), |this| {
                this.tooltip(tooltip("つかんで引くと、ほかのものと結べます"))
            })
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                match *inside {
                    true => this.hovered_pin = Some(pin),
                    false => {
                        this.hovered_pin.take_if(|known| *known == pin);
                    }
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, _, cx| this.press_pin(id, side, event, cx)),
            )
            .into_any_element()
    }

    /// 見せる口の場所と、線がつながっているか、選んでいるか。
    fn ports(&self, visible: &[i64]) -> Vec<(Spot, bool, bool)> {
        if self.wall.look() == BoardLook::Paper {
            return Vec::new();
        }
        let lines = self.lines.iter(&self.wall);
        let mut ports: Vec<_> = lines
            .filter_map(|(_, curve, _)| curve.ports())
            .flatten()
            .map(|spot| (spot, true, false))
            .collect();
        let offered = self.near.filter(|_| self.grab.is_none());
        let offered = offered.into_iter().chain(self.tying.map(|(id, _)| id));
        for piece in offered.filter_map(|id| self.wall.piece(id)) {
            let id = piece.pinned.id;
            if visible.contains(&id) {
                ports.extend(Side::ALL.map(|side| {
                    let pin = Some((id, Some(side)));
                    let strong = self.hovered_pin == pin || self.tying == pin;
                    (side.port(piece.extent()), false, strong)
                }));
            }
        }
        ports
    }

    fn render_untie(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let yarn = self.hovered_yarn?;
        let middle = self.lines.get(yarn)?.middle();
        let at = self.view().to_screen(self.area, middle) - self.area.origin;
        Some(
            div()
                .absolute()
                .left(at.x - px(18.))
                .top(at.y - px(18.))
                .block_mouse_except_scroll()
                .child(
                    Button::new("untie")
                        .kind(ButtonKind::Raised)
                        .icon(Icon::Cut)
                        .tooltip(format!("{}を外す", thread_name(self.wall.look())))
                        .on_click(cx.listener(move |this, _, _, cx| this.untie(yarn, cx))),
                ),
        )
    }

    fn render_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let zoom = |by: f32| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.zoom(this.area.center(), by, cx);
            })
        };
        let (smaller, larger) = (zoom(1. / ZOOM_STEP), zoom(ZOOM_STEP));
        let button = |id, glyph, hint| {
            Button::new(id)
                .kind(ButtonKind::Subtle)
                .icon(glyph)
                .tooltip(hint)
        };
        surface(theme.flyout, theme.radius.control + 4., 14., cx)
            .block_mouse_except_scroll()
            .flex()
            .p(px(3.))
            .child(button("zoom-out", Icon::Subtract, "縮小 (-)").on_click(smaller))
            .child(
                button("zoom-fit", Icon::ZoomFit, "全体を見る (0)")
                    .on_click(cx.listener(|this, _, _, cx| this.look_at_whole(cx))),
            )
            .child(button("zoom-in", Icon::Add, "拡大 (+)").on_click(larger))
    }

    fn render_hint(&self, cx: &App) -> Option<Div> {
        let theme = theme(cx);
        let line = |glyph, text: &'static str| {
            h_flex()
                .gap_3()
                .child(icon(glyph, 18.).text_color(theme.text_secondary))
                .child(text)
        };
        self.wall.pieces.is_empty().then(|| {
            h_flex().absolute().inset_0().justify_center().child(
                surface(theme.card, theme.radius.card, 24., cx)
                    .px_6()
                    .py_5()
                    .child(
                        v_flex()
                            .gap_3()
                            .child(line(
                                Icon::ClipboardPaste,
                                "画像やURLをコピーして Ctrl+V で貼る",
                            ))
                            .child(line(Icon::Images, "画像のファイルをここへドロップする"))
                            .child(line(Icon::Note, "ダブルクリックしてメモを書く"))
                            .child(match self.wall.look() {
                                BoardLook::Paper => line(Icon::Pin, "ピンから引いて、紐で結ぶ"),
                                _ => line(Icon::Link, "縁の点から引いて、線で結ぶ"),
                            }),
                    ),
            )
        })
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self.library.read(cx).title_of(self.subject);
        let title = title.unwrap_or_default().to_owned();
        let anchor = Anchor::default();
        let theme = theme(cx);
        h_flex()
            .w_full()
            .gap(px(10.))
            .child(
                Button::new("board-back")
                    .kind(ButtonKind::Raised)
                    .icon(Icon::ArrowLeft)
                    .tooltip("戻る (Alt+←)")
                    .on_click({
                        let stage = self.stage.clone();
                        move |_, _, cx| {
                            stage.update(cx, Stage::close).ok();
                        }
                    }),
            )
            .child(
                h_flex().flex_1().min_w_0().pl_1().child(
                    div()
                        .font(theme.display.clone())
                        .title()
                        .min_w_0()
                        .truncate()
                        .child(title),
                ),
            )
            .child(
                div().relative().child(anchor.marker()).child(
                    Button::new("board-pin")
                        .kind(ButtonKind::Accent)
                        .icon(Icon::Add)
                        .label("貼る")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let near = this.view().center;
                            this.open_pin_menu(near, anchor.bounds(), window, cx);
                        })),
                ),
            )
    }
}

fn mix(from: Bounds<Pixels>, to: Bounds<Pixels>, share: f32) -> Bounds<Pixels> {
    let mix = |from: Pixels, to: Pixels| from + (to - from) * share;
    Bounds::new(
        point(
            mix(from.origin.x, to.origin.x),
            mix(from.origin.y, to.origin.y),
        ),
        size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    )
}

/// ページの中で、ボードが占める場所。広いウィンドウでは、いっぱいに広げる。
fn board_area(window: &Window) -> Bounds<Pixels> {
    let (left, viewport) = (page_left(window), window.viewport_size());
    let top = PAGE_TOP + 8.;
    Bounds::new(
        point(px(left + PAGE_MARGIN), px(top)),
        size(
            viewport.width - px(left + PAGE_MARGIN * 2.),
            viewport.height - px(top + 24.),
        ),
    )
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let full = board_area(window);
        let look = theme(cx).style.board;
        self.wall.dress(look);
        let moving = self.advance(full, cx.reduce_motion());
        let (area, view) = (self.area, self.view());
        // 広がるにつれて、下のページを隠す。
        let shown = self.shown(window);

        // 拡大している途中の大きさでは描かず、向かっている大きさで1回だけ描く。
        let goal = self.camera.map_or(view, |(_, goal)| goal);
        let density = goal.zoom() * window.scale_factor();
        let visible: Vec<_> = self
            .wall
            .pieces
            .iter()
            .filter(|piece| !self.is_hidden(piece.sheet.extent(), piece.pinned.spot))
            .map(|piece| (piece.pinned.clone(), piece.sheet.clone()))
            .collect();
        let visible_ids: Vec<i64> = visible.iter().map(|(pinned, _)| pinned.id).collect();
        let sheets: Vec<_> = visible
            .iter()
            .filter_map(|(pinned, sheet)| {
                let image = self
                    .sheets
                    .update(cx, |sheets, cx| sheets.show(pinned.id, sheet, density, cx))?;
                let lift = self.lifts.get(&pinned.id).copied().unwrap_or_default();
                Some((image, sheet.clone(), pinned.spot, lift))
            })
            .collect();
        let theme = theme(cx);
        let radius = theme.radius.card;
        let edge = frame_width(radius) + 14.;
        let pointer = (!cx.reduce_motion()).then_some(self.pointer);
        let (page, shadow) = (theme.page, theme.board_shadow(18.));
        let see_through = theme.through.is_some();
        let curves = self.lines.iter(&self.wall).map(|(yarn, curve, grown)| {
            // 札に乗せたら、そこから伸びる線をたどれるようにする。
            let from_card =
                look != BoardLook::Paper && self.hovered.is_some_and(|id| yarn.holds(id));
            let strong = self.hovered_yarn == Some(yarn) || (from_card && self.tying.is_none());
            (curve.clone(), strong, grown)
        });
        let mut curves: Vec<_> = curves.collect();
        // 重なる所では、選んでいる線を上にする。
        curves.sort_by_key(|&(_, strong, _)| strong);
        let paint_curves = move |curves: Vec<(Curve, bool, f32)>, area, window: &mut Window| {
            let place = |spot| view.to_screen(area, spot);
            for (curve, strong, grown) in curves {
                curve.paint(place, view.zoom(), strong, grown, look, window);
            }
        };
        let ports = self.ports(&visible_ids);
        // 札をつなぐ線は、字の上を横切らないように、札の後ろを通す。
        let (wires, yarns) = match look {
            BoardLook::Paper => (Vec::new(), curves),
            BoardLook::Panel | BoardLook::Glass => (curves, Vec::new()),
        };
        let below = move |area: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            paint_ground(area, radius, view, pointer, window, cx);
            inside_frame(area, radius, window, |window| {
                paint_curves(wires, area, window);
                for (image, sheet, spot, lift) in sheets {
                    let at = view.to_screen(area, spot);
                    paint_sheet(image, &sheet, at, view.zoom(), lift, window, cx);
                }
            });
        };

        let loose = self.tying.and_then(|(id, side)| {
            let curve = Curve::loose(&self.wall, id, side, self.spot_at(self.pointer))?;
            Some((curve, look != BoardLook::Paper, 1.))
        });
        let loose: Vec<_> = loose.into_iter().collect();
        let pins: Vec<_> = visible
            .iter()
            .map(|(pinned, _)| {
                let pin = Some((pinned.id, None));
                let tied = self.wall.is_tied(pinned.id) || self.tying == pin;
                let strong = self.hovered_pin == pin;
                (pinned.clone(), tied, strong)
            })
            .collect();
        let this = cx.entity();
        let above = move |area: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let place = |spot| view.to_screen(area, spot);
            inside_frame(area, radius, window, |window| {
                paint_curves(yarns, area, window);
                paint_curves(loose, area, window);
                if look == BoardLook::Paper {
                    for (pinned, tied, strong) in pins {
                        let at = place(pinned.spot);
                        paint_pin(at, &pinned.scrap, view.zoom(), tied, strong, window);
                    }
                }
                for (spot, tied, strong) in ports {
                    paint_port(place(spot), view.zoom(), tied, strong, look, window);
                }
            });
            paint_frame(area, radius, window, cx);
            if moving {
                window.request_animation_frame();
            }
            // つかんだまま外へ出ても追いかけられるように、ウィンドウ全体で受け取る。
            let moved = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() {
                    moved.update(cx, |this, cx| this.on_move(event, cx));
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() && event.button == MouseButton::Left {
                    this.update(cx, |this, cx| {
                        if this.grab.is_some() {
                            this.release(cx);
                        }
                    });
                }
            });
        };

        let pieces: Vec<AnyElement> = visible
            .iter()
            .map(|(pinned, sheet)| self.render_piece(pinned, sheet.extent(), cx))
            .collect();
        let handles: Vec<_> = visible
            .iter()
            .filter_map(|(pinned, _)| self.wall.piece(pinned.id))
            .flat_map(|piece| self.render_handles(piece, cx))
            .collect();
        let left = px(page_left(window));
        let board = div()
            .id("board")
            .test_id("board")
            .absolute()
            .left(area.left() - left)
            .top(area.top())
            .w(area.size.width)
            .h(area.size.height)
            .rounded(px(radius))
            .shadow(shadow)
            .child(
                div()
                    .id("board-ground")
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .cursor(match (&self.grab, self.tying) {
                        (Some(Grab::Ground(_)), _) => CursorStyle::ClosedHand,
                        (_, Some(_)) => CursorStyle::Crosshair,
                        _ => CursorStyle::OpenHand,
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_ground))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.grab = None;
                            if this.tying.take().is_some() {
                                return cx.notify();
                            }
                            let near = this.spot_at(event.position);
                            let anchor = Bounds::new(event.position, Size::default());
                            this.open_pin_menu(near, anchor, window, cx);
                        }),
                    )
                    .on_scroll(cx.listener(|this, event, _, cx| this.on_scroll(event, cx)))
                    .child(canvas(|_, _, _| {}, below).absolute().inset_0())
                    .children(pieces)
                    .child(canvas(|_, _, _| {}, above).absolute().inset_0())
                    .children(handles)
                    .children(self.render_untie(cx))
                    .children(self.render_hint(cx).map(|hint| hint.opacity(shown))),
            )
            .child(
                div()
                    .absolute()
                    .right(px(edge))
                    .bottom(px(edge))
                    .opacity(shown)
                    .child(self.render_tools(cx)),
            );
        div()
            .id("board-page")
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.pointer = window.mouse_position();
                this.pin_files(this.spot_to_pin(), paths.paths(), cx);
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when(!see_through, |this| this.bg(page))
                    .opacity(shown)
                    .children(glass::backdrop(cx)),
            )
            .child(board)
            .child(page_header(self.render_header(cx), None, PAGE_MARGIN, cx).opacity(shown))
            .children(self.render_viewer(window, cx))
    }
}
