//! 文字の入力欄。1行と複数行、日本語入力、選択、元に戻す操作に対応する。

use std::borrow::Cow;
use std::ops::Range;
use std::time::{Duration, Instant};

use gpui::{
    Action, App, AvailableSpace, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    ParentElement as _, Pixels, Point, Render, Role, ScrollEvent, SharedString,
    StatefulInteractiveElement as _, Style, Styled as _, Subscription, Task, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, div, fill, point,
    prelude::FluentBuilder as _, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::layers;
use super::{Button, ButtonKind, CONTROL_HEIGHT, MenuItem, TestId as _, h_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

const BLINK: Duration = Duration::from_millis(530);
const CARET: Pixels = px(1.5);
const MIN_ROWS: usize = 2;
const MAX_ROWS: usize = 6;
const UNDO_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    RowStart,
    RowEnd,
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = text_input, no_json)]
struct Move {
    to: Motion,
    select: bool,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = text_input, no_json)]
struct Erase {
    to: Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = text_input, no_json)]
enum Command {
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Newline,
}

pub fn key_bindings() -> Vec<KeyBinding> {
    const ANY: Option<&str> = Some("TextInput");
    const MULTILINE: Option<&str> = Some("TextInput && multiline");
    let mut keys = Vec::new();
    for (key, shifted, to, context) in [
        ("left", "shift-left", Motion::Left, ANY),
        ("right", "shift-right", Motion::Right, ANY),
        ("ctrl-left", "ctrl-shift-left", Motion::WordLeft, ANY),
        ("ctrl-right", "ctrl-shift-right", Motion::WordRight, ANY),
        ("home", "shift-home", Motion::RowStart, ANY),
        ("end", "shift-end", Motion::RowEnd, ANY),
        ("ctrl-home", "ctrl-shift-home", Motion::Start, ANY),
        ("ctrl-end", "ctrl-shift-end", Motion::End, ANY),
        // 1行の入力欄では、候補の選択などに使えるよう何もしない。
        ("up", "shift-up", Motion::Up, MULTILINE),
        ("down", "shift-down", Motion::Down, MULTILINE),
    ] {
        keys.push(KeyBinding::new(key, Move { to, select: false }, context));
        keys.push(KeyBinding::new(shifted, Move { to, select: true }, context));
    }
    for (key, to) in [
        ("backspace", Motion::Left),
        ("shift-backspace", Motion::Left),
        ("delete", Motion::Right),
        ("ctrl-backspace", Motion::WordLeft),
        ("ctrl-delete", Motion::WordRight),
    ] {
        keys.push(KeyBinding::new(key, Erase { to }, ANY));
    }
    for (key, command, context) in [
        ("ctrl-a", Command::SelectAll, ANY),
        ("ctrl-c", Command::Copy, ANY),
        ("ctrl-x", Command::Cut, ANY),
        ("ctrl-v", Command::Paste, ANY),
        ("ctrl-z", Command::Undo, ANY),
        ("ctrl-y", Command::Redo, ANY),
        ("ctrl-shift-z", Command::Redo, ANY),
        ("enter", Command::Newline, MULTILINE),
        ("shift-enter", Command::Newline, MULTILINE),
    ] {
        keys.push(KeyBinding::new(key, command, context));
    }
    keys
}

pub enum InputEvent {
    Changed,
}

#[derive(Clone)]
struct Snapshot {
    text: String,
    selection: Range<usize>,
}

pub struct TextInput {
    id: &'static str,
    /// 読み上げ用の名前。
    label: SharedString,
    placeholder: SharedString,
    icon: Option<Icon>,
    clearable: bool,
    multiline: bool,
    /// 打った文字を見せない。
    secret: bool,

    focus: FocusHandle,
    text: String,
    selection: Range<usize>,
    /// 選択の始点側にカーソルがある。
    reversed: bool,
    /// 日本語入力で、まだ確定していない範囲。
    marked: Option<Range<usize>>,

    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// 直前の文字入力の時刻と終わりの位置。続けて打った分は、まとめて元に戻す。
    typing: Option<(Instant, usize)>,

    layout: Option<TextLayout>,
    scroll: Point<Pixels>,
    /// 次の描画で、カーソルが見える位置までスクロールする。
    reveal: bool,
    selecting: bool,
    /// 上下に動くとき、短い行を通っても元の横位置へ戻るために覚えておく。
    column: Option<Pixels>,
    caret_visible: bool,
    _blink: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextInput {
    pub fn new(
        id: &'static str,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TextInput {
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = vec![
            cx.on_focus(&focus, window, |this, _, cx| this.start_blinking(cx)),
            cx.on_blur(&focus, window, |this, _, cx| {
                this._blink = Task::ready(());
                this.typing = None;
                this.selecting = false;
                cx.notify();
            }),
        ];
        TextInput {
            id,
            label: label.into(),
            placeholder: SharedString::default(),
            icon: None,
            clearable: false,
            multiline: false,
            secret: false,
            focus,
            text: String::new(),
            selection: 0..0,
            reversed: false,
            marked: None,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
            layout: None,
            scroll: Point::default(),
            reveal: false,
            selecting: false,
            column: None,
            caret_visible: true,
            _blink: Task::ready(()),
            _subscriptions: subscriptions,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> TextInput {
        self.placeholder = placeholder.into();
        self
    }

    pub fn icon(mut self, icon: Icon) -> TextInput {
        self.icon = Some(icon);
        self
    }

    /// 入力があるとき、消すボタンを出す。
    pub fn clearable(mut self) -> TextInput {
        self.clearable = true;
        self
    }

    /// 改行でき、行数に合わせて高さが伸びる。
    pub fn multiline(mut self) -> TextInput {
        self.multiline = true;
        self
    }

    /// 打った文字を伏せ、コピーもできないようにする。
    pub fn secret(mut self) -> TextInput {
        self.secret = true;
        self
    }

    /// 画面に描く文字。伏せるときも、カーソルの位置を求められるように、長さは同じにする。
    fn shown_text(&self) -> Cow<'_, str> {
        match self.secret {
            true => "*".repeat(self.text.len()).into(),
            false => self.text.as_str().into(),
        }
    }

    pub fn initial_text(mut self, text: impl Into<String>) -> TextInput {
        self.text = text.into();
        self.selection = self.text.len()..self.text.len();
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.selection = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.layout = None;
        cx.emit(InputEvent::Changed);
        self.moved(cx);
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.reveal = true;
        self.start_blinking(cx);
    }

    fn start_blinking(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self._blink = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let updated = this.update(cx, |this, cx| {
                    this.caret_visible = !this.caret_visible;
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        });
        cx.notify();
    }

    fn cursor(&self) -> usize {
        match self.reversed {
            true => self.selection.start,
            false => self.selection.end,
        }
    }

    fn move_to(&mut self, index: usize, select: bool, cx: &mut Context<Self>) {
        let anchor = match (select, self.reversed) {
            (false, _) => index,
            (true, true) => self.selection.end,
            (true, false) => self.selection.start,
        };
        self.reversed = index < anchor;
        self.selection = index.min(anchor)..index.max(anchor);
        self.typing = None;
        self.moved(cx);
    }

    fn target(&mut self, motion: Motion) -> usize {
        let cursor = self.cursor();
        let layout = self.layout.as_ref();
        match motion {
            Motion::Left => previous_grapheme(&self.text, cursor),
            Motion::Right => next_grapheme(&self.text, cursor),
            Motion::WordLeft => previous_word(&self.text, cursor),
            Motion::WordRight => next_word(&self.text, cursor),
            Motion::Start => 0,
            Motion::End => self.text.len(),
            Motion::RowStart => layout.map_or(0, |layout| layout.row_at(cursor).start),
            Motion::RowEnd => layout.map_or(self.text.len(), |layout| {
                let ix = layout.row_index(cursor);
                layout.last_index_in_row(ix, &self.text)
            }),
            Motion::Up | Motion::Down => {
                let Some(layout) = layout else {
                    return cursor;
                };
                let position = layout.position(cursor);
                let column = *self.column.get_or_insert(position.x);
                let step = match motion {
                    Motion::Up => -1.,
                    _ => 1.,
                };
                let y = position.y + layout.line_height * (step + 0.5);
                if y < px(0.) {
                    0
                } else if y > layout.height() {
                    self.text.len()
                } else {
                    layout.index(point(column, y), &self.text)
                }
            }
        }
    }

    fn on_move(&mut self, action: &Move, _: &mut Window, cx: &mut Context<Self>) {
        let vertical = matches!(action.to, Motion::Up | Motion::Down);
        if !vertical {
            self.column = None;
        }
        let collapse = !action.select && !self.selection.is_empty();
        let index = match action.to {
            Motion::Left if collapse => self.selection.start,
            Motion::Right if collapse => self.selection.end,
            motion => self.target(motion),
        };
        self.move_to(index, action.select, cx);
    }

    fn on_erase(&mut self, action: &Erase, _: &mut Window, cx: &mut Context<Self>) {
        let range = if self.selection.is_empty() {
            let (cursor, target) = (self.cursor(), self.target(action.to));
            cursor.min(target)..cursor.max(target)
        } else {
            self.selection.clone()
        };
        if !range.is_empty() {
            self.replace(range, "", cx);
        }
    }

    fn on_command(&mut self, command: &Command, _: &mut Window, cx: &mut Context<Self>) {
        self.run(*command, cx);
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        let selected = self.text[self.selection.clone()].to_owned();
        match command {
            Command::SelectAll => {
                self.move_to(0, false, cx);
                self.move_to(self.text.len(), true, cx);
            }
            Command::Copy | Command::Cut => {
                if selected.is_empty() || self.secret {
                    return;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(selected));
                if command == Command::Cut {
                    self.replace(self.selection.clone(), "", cx);
                }
            }
            Command::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace(self.selection.clone(), &text, cx);
                }
            }
            Command::Newline => self.replace(self.selection.clone(), "\n", cx),
            Command::Undo => {
                if let Some(snapshot) = self.undo.pop() {
                    let current = self.snapshot();
                    self.redo.push(current);
                    self.restore(snapshot, cx);
                }
            }
            Command::Redo => {
                if let Some(snapshot) = self.redo.pop() {
                    let current = self.snapshot();
                    self.undo.push(current);
                    self.restore(snapshot, cx);
                }
            }
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            selection: self.selection.clone(),
        }
    }

    fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.text = snapshot.text;
        self.selection = snapshot.selection;
        self.reversed = false;
        self.marked = None;
        self.typing = None;
        self.changed(cx);
    }

    fn remember(&mut self) {
        let snapshot = self.snapshot();
        self.undo.push(snapshot);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        // Enterキーは、確定した文字としても届く。
        if !self.multiline && matches!(text, "\n" | "\r" | "\r\n") {
            return;
        }
        let text = match self.multiline {
            true => text.replace("\r\n", "\n"),
            false => text.replace("\r\n", " ").replace('\n', " "),
        };
        // 変換を確定したときの元の状態は、変換を始めたときに覚えてある。
        if self.marked.take().is_none() {
            let continues = self.typing.is_some_and(|(time, end)| {
                time.elapsed() < Duration::from_secs(1) && range == (end..end)
            });
            let typed = text.graphemes(true).count() == 1 && text != "\n";
            if !(continues && typed) {
                self.remember();
            }
            self.typing = typed.then(|| (Instant::now(), range.start + text.len()));
        } else {
            self.typing = None;
        }
        self.text.replace_range(range.clone(), &text);
        let end = range.start + text.len();
        self.selection = end..end;
        self.reversed = false;
        self.column = None;
        self.changed(cx);
    }

    fn index_for_mouse(&self, position: Point<Pixels>) -> usize {
        self.layout.as_ref().map_or(0, |layout| {
            let text = self.shown_text();
            let index = layout.index(position - layout.bounds.origin + self.scroll, &text);
            (0..=index)
                .rev()
                .find(|&index| self.text.is_char_boundary(index))
                .unwrap_or_default()
        })
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let index = self.index_for_mouse(event.position);
        self.column = None;
        match event.click_count {
            1 => {
                self.move_to(index, event.modifiers.shift, cx);
                self.selecting = true;
            }
            2 => {
                let word = word_at(&self.text, index);
                self.move_to(word.start, false, cx);
                self.move_to(word.end, true, cx);
            }
            _ => self.run(Command::SelectAll, cx),
        }
    }

    fn open_context_menu(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let has_selection = !self.selection.is_empty();
        let can_paste = cx
            .read_from_clipboard()
            .is_some_and(|item| item.text().is_some());
        let view = cx.entity();
        let item = |label: &'static str, command: Command, enabled: bool| {
            let view = view.clone();
            MenuItem::new(label)
                .disabled(!enabled)
                .on_click(move |_, cx| view.update(cx, |this, cx| this.run(command, cx)))
        };
        let items = vec![
            item("切り取り", Command::Cut, has_selection),
            item("コピー", Command::Copy, has_selection),
            item("貼り付け", Command::Paste, can_paste),
            item("すべて選択", Command::SelectAll, !self.text.is_empty()),
        ];
        layers::open_menu(
            Bounds::new(event.position, size(px(0.), px(0.))),
            items,
            window,
            cx,
        );
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = &self.layout else {
            return;
        };
        let max = (layout.height() - layout.bounds.size.height).max(px(0.));
        let delta = event.delta.pixel_delta(layout.line_height).y;
        let y = (self.scroll.y - delta).clamp(px(0.), max);
        // 端まで来たら、外側のページをスクロールさせる。
        if y != self.scroll.y {
            self.scroll.y = y;
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn index_from_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        for (index, c) in self.text.char_indices() {
            if utf16 >= offset {
                return index;
            }
            utf16 += c.len_utf16();
        }
        self.text.len()
    }

    fn to_utf16(&self, index: usize) -> usize {
        self.text[..index].encode_utf16().count()
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.index_from_utf16(range.start)..self.index_from_utf16(range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }
}

fn previous_grapheme(text: &str, index: usize) -> usize {
    text[..index]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(ix, _)| ix)
}

fn next_grapheme(text: &str, index: usize) -> usize {
    text[index..]
        .graphemes(true)
        .next()
        .map_or(text.len(), |grapheme| index + grapheme.len())
}

fn previous_word(text: &str, index: usize) -> usize {
    text[..index]
        .split_word_bound_indices()
        .rfind(|(_, word)| !word.trim().is_empty())
        .map_or(0, |(ix, _)| ix)
}

fn next_word(text: &str, index: usize) -> usize {
    text[index..]
        .split_word_bound_indices()
        .skip(1)
        .find(|(_, word)| !word.trim().is_empty())
        .map_or(text.len(), |(ix, _)| index + ix)
}

fn word_at(text: &str, index: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .map(|(ix, word)| ix..ix + word.len())
        .find(|range| index < range.end)
        .unwrap_or(text.len()..text.len())
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.range_from_utf16(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selection.clone());
        self.replace(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.range_from_utf16(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selection.clone());
        if self.marked.is_none() {
            self.remember();
            self.typing = None;
        }
        self.text.replace_range(range.clone(), text);
        let end = range.start + text.len();
        self.marked = (!text.is_empty()).then_some(range.start..end);
        // 渡される選択範囲は、差し込んだ文字列の先頭から数えたもの。
        let start = self.to_utf16(range.start);
        let length = text.encode_utf16().count();
        self.selection = selection.map_or(end..end, |selection| {
            self.range_from_utf16(
                &(start + selection.start.min(length)..start + selection.end.min(length)),
            )
        });
        self.reversed = false;
        self.changed(cx);
    }

    /// 変換候補の窓を、カーソルの下に出すために使われる。
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.range_from_utf16(&range);
        let start = layout.position(range.start);
        let end = layout.position(range.end);
        let width = match start.y == end.y {
            true => end.x - start.x,
            false => px(0.),
        };
        Some(Bounds::new(
            bounds.origin + start - self.scroll,
            size(width, layout.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.to_utf16(self.index_for_mouse(point)))
    }
}

/// 折り返しまで済ませた文字の配置。座標は文字列の左上が原点。
struct TextLayout {
    /// 改行で区切った行と、その行が始まる位置。
    lines: Vec<(usize, WrappedLine)>,
    /// 画面上の行。
    rows: Vec<Row>,
    line_height: Pixels,
    bounds: Bounds<Pixels>,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    start: usize,
    end: usize,
    /// `lines` の番号。空の行では `None`。
    line: Option<usize>,
}

impl TextLayout {
    fn new(
        text: &str,
        runs: &[TextRun],
        wrap: Option<Pixels>,
        font_size: Pixels,
        line_height: Pixels,
        window: &Window,
    ) -> TextLayout {
        let shaped = window
            .text_system()
            .shape_text(text.to_owned().into(), font_size, runs, wrap, None)
            .unwrap_or_default();
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let mut start = 0;
        for line in shaped {
            let mut row_start = start;
            for boundary in line.wrap_boundaries() {
                let glyph = &line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix];
                let row_end = start + glyph.index;
                rows.push(Row {
                    start: row_start,
                    end: row_end,
                    line: Some(lines.len()),
                });
                row_start = row_end;
            }
            let end = start + line.len();
            rows.push(Row {
                start: row_start,
                end,
                line: Some(lines.len()),
            });
            lines.push((start, line));
            start = end + 1;
        }
        if rows.last().is_none_or(|row| row.end < text.len()) {
            rows.push(Row {
                start: text.len(),
                end: text.len(),
                line: None,
            });
        }
        TextLayout {
            lines,
            rows,
            line_height,
            bounds: Bounds::default(),
        }
    }

    fn height(&self) -> Pixels {
        self.line_height * self.rows.len() as f32
    }

    fn width(&self) -> Pixels {
        self.lines
            .iter()
            .map(|(_, line)| line.width())
            .fold(px(0.), Pixels::max)
    }

    fn row_index(&self, index: usize) -> usize {
        self.rows
            .iter()
            .rposition(|row| row.start <= index)
            .unwrap_or(0)
    }

    fn row_at(&self, index: usize) -> &Row {
        &self.rows[self.row_index(index)]
    }

    /// 折り返した行の終わりは次の行の始まりと同じ位置なので、1文字手前にする。
    fn last_index_in_row(&self, row: usize, text: &str) -> usize {
        let end = self.rows[row].end;
        match self.rows.get(row + 1) {
            Some(next) if next.start == end && end > self.rows[row].start => {
                previous_grapheme(text, end)
            }
            _ => end,
        }
    }

    fn x_in_row(&self, row: &Row, index: usize) -> Pixels {
        let Some((start, line)) = row.line.and_then(|ix| self.lines.get(ix)) else {
            return px(0.);
        };
        let layout = &line.unwrapped_layout;
        layout.x_for_index(index - start) - layout.x_for_index(row.start - start)
    }

    fn position(&self, index: usize) -> Point<Pixels> {
        let ix = self.row_index(index);
        let row = &self.rows[ix];
        point(
            self.x_in_row(row, index.min(row.end)),
            self.line_height * ix as f32,
        )
    }

    fn index(&self, position: Point<Pixels>, text: &str) -> usize {
        let row_ix = (position.y / self.line_height).floor().max(0.) as usize;
        let row_ix = row_ix.min(self.rows.len() - 1);
        let row = &self.rows[row_ix];
        let Some((start, line)) = row.line.and_then(|ix| self.lines.get(ix)) else {
            return row.start;
        };
        let layout = &line.unwrapped_layout;
        let x = position.x.max(px(0.)) + layout.x_for_index(row.start - start);
        let index = start + layout.closest_index_for_x(x);
        index.clamp(row.start, self.last_index_in_row(row_ix, text))
    }

    /// 選択範囲を塗る四角。画面上の行ごとに1つ。
    fn selection(&self, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| range.start <= row.end && row.start < range.end)
            .map(|(ix, row)| {
                let left = self.x_in_row(row, range.start.max(row.start));
                let mut right = self.x_in_row(row, range.end.min(row.end));
                if range.end > row.end {
                    // 改行も選ばれていることが分かるように、少しはみ出させる。
                    right += px(4.);
                }
                let y = self.line_height * ix as f32;
                Bounds::new(point(left, y), size(right - left, self.line_height))
            })
            .collect()
    }
}

/// 入力欄の文字の部分。
struct TextArea(Entity<TextInput>);

struct Prepared {
    layout: TextLayout,
    placeholder: Option<TextLayout>,
    selection: Vec<Bounds<Pixels>>,
    caret: Option<PaintQuad>,
    scroll: Point<Pixels>,
}

impl Element for TextArea {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.0.read(cx);
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !input.multiline {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), ());
        }
        let text = input.text.clone();
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let runs = [text_style.to_run(text.len())];
        let layout_id =
            window.request_measured_layout(style, move |known, available, window, _| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let layout = TextLayout::new(&text, &runs, width, font_size, line_height, window);
                let rows = layout.rows.len().clamp(MIN_ROWS, MAX_ROWS);
                size(width.unwrap_or_default(), line_height * rows as f32)
            });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let theme = theme(cx);
        let input = self.0.read(cx);
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let run = text_style.to_run(input.text.len());
        let runs: Vec<TextRun> = match &input.marked {
            None => vec![run],
            Some(marked) => [
                (marked.start, false),
                (marked.len(), true),
                (input.text.len() - marked.end, false),
            ]
            .into_iter()
            .filter(|(len, _)| *len > 0)
            .map(|(len, marked)| TextRun {
                len,
                underline: marked.then_some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.),
                    wavy: false,
                }),
                ..run.clone()
            })
            .collect(),
        };
        let wrap = input.multiline.then_some(bounds.size.width);
        let mut layout = TextLayout::new(
            &input.shown_text(),
            &runs,
            wrap,
            font_size,
            line_height,
            window,
        );
        layout.bounds = bounds;

        let placeholder = (input.text.is_empty() && !input.placeholder.is_empty()).then(|| {
            let mut run = text_style.to_run(input.placeholder.len());
            run.color = theme.text_secondary;
            TextLayout::new(
                &input.placeholder,
                &[run],
                wrap,
                font_size,
                line_height,
                window,
            )
        });

        let caret = layout.position(input.cursor());
        let mut scroll = input.scroll;
        if input.reveal {
            let limit = point(
                (bounds.size.width - CARET).max(px(0.)),
                (bounds.size.height - line_height).max(px(0.)),
            );
            scroll.x = scroll.x.clamp((caret.x - limit.x).max(px(0.)), caret.x);
            scroll.y = scroll.y.clamp((caret.y - limit.y).max(px(0.)), caret.y);
        }
        let max_x = (layout.width() + CARET - bounds.size.width).max(px(0.));
        let max_y = (layout.height() - bounds.size.height).max(px(0.));
        scroll.x = scroll.x.clamp(px(0.), max_x);
        scroll.y = scroll.y.clamp(px(0.), max_y);

        let origin = bounds.origin - scroll;
        let selection = match input.selection.is_empty() {
            true => Vec::new(),
            false => layout
                .selection(&input.selection)
                .into_iter()
                .map(|rect| Bounds::new(rect.origin + origin, rect.size))
                .collect(),
        };
        let show_caret = input.selection.is_empty()
            && input.caret_visible
            && input.focus.is_focused(window)
            && window.is_window_active();
        let caret = show_caret.then(|| {
            fill(
                Bounds::new(
                    origin + caret + point(px(0.), px(1.)),
                    size(CARET, line_height - px(2.)),
                ),
                theme.text,
            )
        });
        Prepared {
            layout,
            placeholder,
            selection,
            caret,
            scroll,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.0.read(cx);
        let (focus, selecting) = (input.focus.clone(), input.selecting);
        let handler = ElementInputHandler::new(bounds, self.0.clone());
        window.handle_input(&focus, handler, cx);

        let selection_color = theme(cx).selection;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for rect in prepared.selection.drain(..) {
                window.paint_quad(fill(rect, selection_color));
            }
            let layout = prepared.placeholder.as_ref().unwrap_or(&prepared.layout);
            let mut origin = bounds.origin - prepared.scroll;
            for (_, line) in &layout.lines {
                // 1文字も描けない場合に画面全体を落とすより、その行を飛ばす。
                let _ = line.paint(
                    origin,
                    layout.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                origin.y += line.size(layout.line_height).height;
            }
            if let Some(caret) = prepared.caret.take() {
                window.paint_quad(caret);
            }
        });

        if selecting {
            // 入力欄の外までドラッグしても選択を続けられるように、ウィンドウ全体で受ける。
            let view = self.0.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() {
                    view.update(cx, |this, cx| {
                        let index = this.index_for_mouse(event.position);
                        if this.selecting && index != this.cursor() {
                            this.move_to(index, true, cx);
                        }
                    });
                }
            });
            let view = self.0.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() {
                    view.update(cx, |this, _| this.selecting = false);
                }
            });
        }

        let layout = std::mem::replace(
            &mut prepared.layout,
            TextLayout {
                lines: Vec::new(),
                rows: Vec::new(),
                line_height: px(0.),
                bounds,
            },
        );
        let scroll = prepared.scroll;
        self.0.update(cx, |input, _| {
            input.layout = Some(layout);
            input.scroll = scroll;
            input.reveal = false;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let focused = self.focus.is_focused(window);
        let clear = (self.clearable && !self.text.is_empty()).then(|| {
            div().mr(px(-12.)).child(
                Button::new(SharedString::from(format!("{}-clear", self.id)))
                    .kind(ButtonKind::Subtle)
                    .icon(Icon::Dismiss)
                    .tooltip("消去")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_text("", cx);
                        this.focus.focus(window, cx);
                    })),
            )
        });
        let role = match self.multiline {
            true => Role::MultilineTextInput,
            false => Role::TextInput,
        };
        let context = match self.multiline {
            true => "TextInput multiline",
            false => "TextInput",
        };
        let hover = theme.button_hover;
        h_flex()
            .id(self.id)
            .test_id(self.id)
            .role(role)
            .aria_label(self.label.clone())
            .aria_value(self.shown_text().into_owned())
            .key_context(context)
            .track_focus(&self.focus)
            .tab_index(0)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::on_move))
            .on_action(cx.listener(Self::on_erase))
            .on_action(cx.listener(Self::on_command))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::open_context_menu))
            .when(self.multiline, |this| {
                this.on_scroll(cx.listener(Self::on_scroll))
            })
            .relative()
            .overflow_hidden()
            .w_full()
            .min_h(px(CONTROL_HEIGHT))
            .gap_2()
            .px(px(12.))
            .when(self.multiline, |this| this.py(px(8.)))
            .rounded(px(theme.radius.control))
            .when(theme.has_badges(), |this| {
                this.border_1().border_color(theme.stroke)
            })
            .body()
            .text_color(theme.text)
            .map(|this| match focused {
                // ガラスの上では、周りの面と同じ色の四角を置くと、穴が開いたように見える。
                true if theme.is_glass() => this.bg(theme.control_hover).shadow(theme.focus_ring()),
                true => this.bg(theme.card).shadow(theme.focus_ring()),
                false => this.bg(theme.button).hover(move |style| style.bg(hover)),
            })
            .children(
                self.icon
                    .map(|name| icon(name, 16.).text_color(theme.text_secondary)),
            )
            .child(div().flex_1().min_w_0().child(TextArea(cx.entity())))
            .children(clear)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn open<'a>(
        cx: &'a mut TestAppContext,
        multiline: bool,
        text: &'static str,
    ) -> (Entity<TextInput>, &'a mut VisualTestContext) {
        cx.update(|cx| crate::ui::init(&Default::default(), cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            let input = TextInput::new("input", "入力", window, cx).initial_text(text);
            match multiline {
                true => input.multiline(),
                false => input,
            }
        });
        cx.update(|window, cx| {
            window.activate_window();
            view.read(cx).focus.clone().focus(window, cx);
        });
        cx.run_until_parked();
        (view, cx)
    }

    fn state(view: &Entity<TextInput>, cx: &mut VisualTestContext) -> (String, Range<usize>) {
        view.read_with(cx, |input, _| (input.text.clone(), input.selection.clone()))
    }

    #[gpui::test]
    fn edits_by_grapheme_and_word(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, false, "abc 家族👨‍👩‍👧");
        cx.simulate_keystrokes("backspace");
        assert_eq!(state(&view, cx).0, "abc 家族");
        cx.simulate_keystrokes("ctrl-home delete");
        assert_eq!(state(&view, cx).0, "bc 家族");
        cx.simulate_keystrokes("ctrl-delete");
        assert_eq!(state(&view, cx).0, "家族");
        cx.simulate_keystrokes("shift-end");
        cx.simulate_input("Z");
        assert_eq!(state(&view, cx), ("Z".into(), 1..1));
    }

    #[gpui::test]
    fn undo_joins_continuous_typing(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, false, "");
        for key in ["a", "b", "c"] {
            cx.simulate_input(key);
        }
        cx.simulate_keystrokes("ctrl-a ctrl-x");
        assert_eq!(state(&view, cx).0, "");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&view, cx).0, "abc");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&view, cx).0, "");
        cx.simulate_keystrokes("ctrl-y ctrl-y ctrl-v");
        assert_eq!(state(&view, cx).0, "abc");
    }

    #[gpui::test]
    fn composes_japanese_and_undoes_it_at_once(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, false, "A🙂Z");
        view.update_in(cx, |input, window, cx| {
            // 「🙂」はUTF-16では2文字ぶん。
            input.replace_and_mark_text_in_range(Some(3..3), "か", Some(1..1), window, cx);
            input.replace_and_mark_text_in_range(None, "かん", Some(2..2), window, cx);
            assert_eq!(input.text, "A🙂かんZ");
            assert_eq!(input.marked_text_range(window, cx), Some(3..5));
            input.replace_text_in_range(None, "漢", window, cx);
            assert_eq!((input.text.as_str(), &input.marked), ("A🙂漢Z", &None));
            input.run(Command::Undo, cx);
            assert_eq!(input.text, "A🙂Z");
        });
    }

    #[gpui::test]
    fn moves_between_rows_and_keeps_the_column(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, true, "abcdef\n\nabcdef");
        cx.simulate_keystrokes("ctrl-home right right right down");
        assert_eq!(state(&view, cx).1, 7..7);
        cx.simulate_keystrokes("down");
        assert_eq!(state(&view, cx).1, 11..11);
        cx.simulate_keystrokes("home shift-up shift-up");
        assert_eq!(state(&view, cx).1, 0..8);
        cx.simulate_keystrokes("ctrl-end enter");
        assert_eq!(state(&view, cx).0, "abcdef\n\nabcdef\n");
        view.read_with(cx, |input, _| {
            assert_eq!(input.layout.as_ref().unwrap().rows.len(), 4);
        });
    }

    #[gpui::test]
    fn a_single_line_never_contains_a_newline(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, false, "");
        cx.write_to_clipboard(ClipboardItem::new_string("a\r\nb\nc".into()));
        cx.simulate_keystrokes("ctrl-v enter");
        assert_eq!(state(&view, cx).0, "a b c");
    }
}
