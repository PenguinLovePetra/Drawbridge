//! ページごとに1枚だけ開くボードの、開け閉め。
//!
//! ゲームでもアニメでも同じに動くように、ページはこれを1つ持ち、開いているボードを上に重ねる。

use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    Styled as _, Window, div,
};

use super::BoardView;
use crate::app::Library;
use crate::domain::Subject;
use crate::ui::components::Anchor;
use crate::ui::components::motion::FLIGHT;
use crate::ui::theme::theme;

pub struct Stage {
    library: Entity<Library>,
    board: Option<Entity<BoardView>>,
}

impl Stage {
    pub fn new(library: Entity<Library>) -> Stage {
        Stage {
            library,
            board: None,
        }
    }

    /// 後ろのページと、その上のボード。広がりきったら、後ろは描かない。Tabキーでも選べなくなる。
    pub fn over(&self, page: AnyElement, window: &Window, cx: &App) -> Vec<AnyElement> {
        let Some(board) = &self.board else {
            return vec![page];
        };
        let (settled, shown) = (board.read(cx).is_settled(), board.read(cx).shown(window));
        // ウィンドウの後ろを透かすときは、上に色を敷いて隠せないので、ページのほうを消していく。
        let faded = match theme(cx).through {
            Some(_) => 1. - shown.clamp(0., 1.),
            None => 1.,
        };
        let page = div().size_full().opacity(faded).child(page);
        let page = (!settled).then(|| page.into_any_element());
        page.into_iter()
            .chain([board.clone().into_any_element()])
            .collect()
    }

    /// `home` は、詳細にある小さな見本の場所。そこから広がり、閉じるとそこへ戻る。
    pub fn open(
        &mut self,
        subject: Subject,
        home: Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (library, stage) = (self.library.clone(), cx.weak_entity());
        let board = cx.new(|cx| BoardView::new(library, stage, subject, home, window, cx));
        self.board = Some(board.clone());
        after_flight(cx, move |_, cx| {
            board.update(cx, |board, cx| board.settle(cx));
        });
        cx.notify();
    }

    /// 見本まで縮んでから閉じる。
    pub fn close(&mut self, cx: &mut Context<Self>) {
        let Some(board) = self.board.clone() else {
            return;
        };
        if cx.reduce_motion() {
            self.board = None;
        } else if board.read(cx).is_settled() {
            board.update(cx, |board, cx| board.leave(cx));
            after_flight(cx, move |this, _| {
                this.board.take_if(|open| *open == board);
            });
        }
        cx.notify();
    }

    /// 動きを見せずに、すぐ片付ける。
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.board = None;
        cx.notify();
    }

    /// 1つ戻る。ボードが開いていなければ `false`。
    pub fn step_back(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(board) = &self.board else {
            return false;
        };
        if !board.update(cx, |board, cx| board.step_back(cx)) {
            self.close(cx);
        }
        true
    }
}

/// ボードが飛び終わってから行う。
fn after_flight(cx: &Context<Stage>, run: impl FnOnce(&mut Stage, &mut Context<Stage>) + 'static) {
    cx.spawn(async move |this, cx| {
        let flight = Duration::from_millis(FLIGHT);
        cx.background_executor().timer(flight).await;
        this.update(cx, |this, cx| {
            run(this, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}
