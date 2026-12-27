//! 1つの項目の詳細で使う、カードの並べ方。ウィンドウの幅に合わせて組み替える。

use gpui::{
    AnimationElement, AnyElement, App, Div, IntoElement, ParentElement as _, Styled as _, Window,
    div, px,
};

use super::components::motion::rise;
use super::components::{CardShadows, v_flex};
use super::{content_width, page_margin};

const COLUMN_GAP: f32 = 24.;
const CARD_GAP: f32 = 16.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrangement {
    /// カバーの横に状態。メモと履歴は、その下に積む。
    Stacked,
    /// カバー、状態、メモを横に並べ、履歴はその下。
    Beside,
    /// 履歴まで横に並べて、1画面に収める。
    Columns,
}

/// 詳細に並べる部品。カバーのほかはカード。
pub struct Parts {
    pub summary: AnyElement,
    pub facts: AnyElement,
    pub memos: AnyElement,
    pub history: AnyElement,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailLayout {
    arrangement: Arrangement,
    pub cover: f32,
    /// 状態とメモの列。
    facts: f32,
    /// ボードの見本の、最小の高さ。
    board: f32,
    /// 履歴のカードの幅。
    pub history: f32,
}

impl DetailLayout {
    pub fn fit(window: &Window) -> DetailLayout {
        DetailLayout::for_width(content_width(window))
    }

    fn for_width(width: f32) -> DetailLayout {
        let cover = (width * 0.19).clamp(176., 300.).floor();
        let arrangement = match width {
            ..940. => Arrangement::Stacked,
            ..1720. => Arrangement::Beside,
            _ => Arrangement::Columns,
        };
        let facts = (width * 0.24).clamp(400., 560.).floor();
        let history = match arrangement {
            Arrangement::Columns => width - cover - facts - COLUMN_GAP - CARD_GAP,
            _ => width,
        };
        DetailLayout {
            arrangement,
            cover,
            facts,
            board: match arrangement {
                Arrangement::Columns => (facts * 0.5).floor(),
                _ => 136.,
            },
            history,
        }
    }

    /// カバーとボタンの横で余る高さを、ボードの見本が使う。
    pub fn spare(&self, board: impl IntoElement) -> Div {
        div().flex().flex_1().min_h(px(self.board)).child(board)
    }

    pub fn arrange(&self, parts: Parts, shadows: &CardShadows, window: &Window, cx: &App) -> Div {
        let Parts {
            summary,
            facts,
            memos,
            history,
        } = parts;
        let state = match self.arrangement {
            Arrangement::Columns => v_flex(),
            _ => v_flex().flex_1(),
        };
        // カードは、上から順に少しずつ遅れて浮き上がる。
        let facts = rise(state.child(facts), "facts-in", 60, cx);
        let memos = rise(div().flex().flex_1().child(memos), "memos-in", 100, cx);
        let history = rise(div().flex().flex_1().child(history), "history-in", 140, cx);
        let cards = v_flex().flex_1().min_w_0().gap(px(CARD_GAP));
        let row = || div().flex().gap(px(COLUMN_GAP));
        let line = |card: AnimationElement<Div>| div().flex().child(card);
        let content = match self.arrangement {
            Arrangement::Stacked => v_flex()
                .gap(px(COLUMN_GAP))
                .child(row().child(summary).child(cards.child(facts)))
                .child(line(memos))
                .child(line(history)),
            Arrangement::Beside => v_flex()
                .gap(px(COLUMN_GAP))
                .child(
                    row()
                        .child(summary)
                        .child(cards.child(facts))
                        .child(line(memos).flex_1().min_w_0()),
                )
                .child(line(history)),
            Arrangement::Columns => row().child(summary).child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(CARD_GAP))
                    .child(
                        cards
                            .flex_none()
                            .w(px(self.facts))
                            .child(facts)
                            .child(memos),
                    )
                    .child(line(history).flex_1().min_w_0()),
            ),
        };
        div()
            .relative()
            .px(px(page_margin(window)))
            .pb_8()
            .child(shadows.layer())
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_width_leaves_room_for_the_cards() {
        let mut width = 584.;
        while width < 2400. {
            let layout = DetailLayout::for_width(width);
            let beside = width - layout.cover - COLUMN_GAP;
            let facts = match layout.arrangement {
                Arrangement::Stacked => beside,
                Arrangement::Beside => (beside - COLUMN_GAP) / 2.,
                Arrangement::Columns => layout.facts,
            };
            assert!(facts >= 350., "{width}: {facts}");
            assert!(layout.history >= 584., "{width}: {}", layout.history);
            width += 1.;
        }
    }
}
