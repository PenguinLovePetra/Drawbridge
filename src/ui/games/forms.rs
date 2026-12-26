//! ゲームの追加・編集と、プレイ記録の手動追加。

use std::path::PathBuf;

use chrono::NaiveDate;
use gpui::{
    App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::app::{GameField, Library, Rejected, SessionField};
use crate::domain::{
    Game, GameInput, SessionInput, day_of, format_date_time, now, parse_date_time,
};
use crate::ui::components::layers::open_dialog;
use crate::ui::components::tooltip;
use crate::ui::components::{Button, Form, TextInput, date_button, h_flex, v_flex};
use crate::ui::icon::{Icon, icon};
use crate::ui::theme::{TextRamp as _, theme};

pub(super) const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "gif"];

/// 直すべき入力欄へ移り、出すべきメッセージを返す。`None` なら、閉じてよい。
pub(super) fn focus_wrong_field<F>(
    result: Result<(), Rejected<F>>,
    input: impl FnOnce(F) -> Entity<TextInput>,
    window: &mut Window,
    cx: &mut App,
) -> Option<&'static str> {
    match result {
        Ok(()) => None,
        Err(Rejected::Wrong(field, message)) => {
            input(field).focus_handle(cx).focus(window, cx);
            Some(message)
        }
        Err(Rejected::NotSaved) => Some("保存できませんでした"),
    }
}

fn text_input(
    id: &'static str,
    label: &'static str,
    value: impl Into<String>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextInput> {
    let value = value.into();
    cx.new(|cx| TextInput::new(id, label, window, cx).initial_text(value))
}

pub(super) fn field(glyph: Icon, label: &'static str, control: impl IntoElement, cx: &App) -> Div {
    let color = theme(cx).text_secondary;
    v_flex()
        .gap(px(6.))
        .child(
            h_flex()
                .gap(px(6.))
                .caption()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(icon(glyph, 14.).text_color(color))
                .child(label),
        )
        .child(control)
}

// ---- ゲームの追加・編集 ----

struct GameForm {
    library: Entity<Library>,
    game_id: Option<i64>,
    /// 起動のしかたが決まっているゲームには、exeと引数を入力させない。
    has_launcher: bool,
    title: Entity<TextInput>,
    exe: Entity<TextInput>,
    dir: Entity<TextInput>,
    args: Entity<TextInput>,
    cover: Entity<TextInput>,
    error: Option<&'static str>,
}

/// `exe` があれば、それを選んだ状態で開く。
pub fn open_add_form(
    library: Entity<Library>,
    exe: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    open_game_form(library, None, exe, window, cx);
}

pub(super) fn open_edit_form(
    library: Entity<Library>,
    game_id: i64,
    window: &mut Window,
    cx: &mut App,
) {
    open_game_form(library, Some(game_id), None, window, cx);
}

fn open_game_form(
    library: Entity<Library>,
    game_id: Option<i64>,
    dropped: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    let game = game_id.and_then(|id| library.read(cx).game(id).cloned());
    let game = game.as_ref();
    let path = |path: Option<&PathBuf>| {
        path.map_or(String::new(), |path| path.to_string_lossy().into_owned())
    };
    let title = game.map_or(String::new(), |game| game.title.clone());
    let args = game.map_or(String::new(), |game| game.launch_args.clone());
    let exe = path(game.and_then(|game| game.exe_path.as_ref()));
    let dir = path(game.and_then(|game| game.install_dir.as_ref()));
    let cover_hint = match game_id {
        Some(_) => "変更しない場合は空のまま",
        None => "",
    };
    let form = GameForm {
        library,
        game_id,
        has_launcher: game.is_some_and(Game::has_launcher),
        title: text_input("form-title", "タイトル", title, window, cx),
        exe: text_input("form-exe", "実行ファイル", exe, window, cx),
        dir: text_input("form-dir", "ゲームのフォルダー", dir, window, cx),
        args: text_input("form-args", "起動オプション", args, window, cx),
        cover: cx.new(|cx| {
            TextInput::new("form-cover", "カバー画像", window, cx).placeholder(cover_hint)
        }),
        error: None,
    };
    let form = cx.new(|_| form);
    if let Some(exe) = dropped {
        form.update(cx, |form, cx| form.set_path(&form.exe.clone(), exe, cx));
    }
    open_dialog(form, window, cx);
}

impl GameForm {
    /// エクスプローラーの「パスのコピー」で付く引用符は取り除く。
    fn text(input: &Entity<TextInput>, cx: &App) -> String {
        input.read(cx).text().trim().trim_matches('"').to_owned()
    }

    fn save(&self, cx: &mut Context<Self>) -> Result<(), Rejected<GameField>> {
        let path = |input| {
            Some(GameForm::text(input, cx))
                .filter(|text| !text.is_empty())
                .map(PathBuf::from)
        };
        let input = GameInput {
            title: GameForm::text(&self.title, cx),
            exe_path: path(&self.exe),
            install_dir: path(&self.dir),
            // 引数の引用符には意味があるので、そのまま残す。
            launch_args: self.args.read(cx).text().trim().to_owned(),
        };
        let (id, cover) = (self.game_id, path(&self.cover));
        self.library
            .update(cx, |library, cx| library.save_game(id, &input, cover, cx))
    }

    fn input(&self, field: GameField) -> Entity<TextInput> {
        match field {
            GameField::Title => self.title.clone(),
            GameField::Exe => self.exe.clone(),
            GameField::Dir => self.dir.clone(),
            GameField::Cover => self.cover.clone(),
        }
    }

    fn set_path(&mut self, target: &Entity<TextInput>, path: PathBuf, cx: &mut Context<Self>) {
        let text = path.to_string_lossy().into_owned();
        target.update(cx, |input, cx| input.set_text(text, cx));
        if *target == self.exe
            && GameForm::text(&self.title, cx).is_empty()
            && let Some(name) = path.file_stem()
        {
            let name = name.to_string_lossy().into_owned();
            self.title.update(cx, |input, cx| input.set_text(name, cx));
        }
    }

    fn path_row(
        &self,
        id: &'static str,
        directories: bool,
        input: &Entity<TextInput>,
        cx: &Context<Self>,
    ) -> Div {
        let target = input.clone();
        let browse = Button::new(id)
            .icon(Icon::FolderOpen)
            .label("参照")
            .on_click(cx.listener(move |_, _, _, cx| {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: !directories,
                    directories,
                    multiple: false,
                    prompt: None,
                });
                let target = target.clone();
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await
                        && let Some(path) = paths.into_iter().next()
                    {
                        this.update(cx, |this, cx| this.set_path(&target, path, cx))
                            .ok();
                    }
                })
                .detach();
            }));
        h_flex()
            .gap_2()
            .child(div().flex_1().min_w_0().child(input.clone()))
            .child(browse)
    }
}

impl Form for GameForm {
    fn title(&self) -> SharedString {
        match self.game_id {
            Some(_) => "ゲームを編集".into(),
            None => "ゲームを追加".into(),
        }
    }

    fn submit_label(&self) -> SharedString {
        "保存".into()
    }

    fn submit_icon(&self) -> Icon {
        Icon::Save
    }

    fn error(&self) -> Option<SharedString> {
        self.error.map(Into::into)
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.title.focus_handle(cx))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let result = self.save(cx);
        self.error = focus_wrong_field(result, |field| self.input(field), window, cx);
        self.error.is_none()
    }
}

impl Render for GameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_4()
            .child(field(Icon::Title, "タイトル", self.title.clone(), cx))
            .when(!self.has_launcher, |this| {
                this.child(field(
                    Icon::Apps,
                    "実行ファイル",
                    self.path_row("browse-exe", false, &self.exe, cx),
                    cx,
                ))
                .child(field(
                    Icon::Code,
                    "起動オプション（任意）",
                    self.args.clone(),
                    cx,
                ))
            })
            .child(
                field(
                    Icon::FolderOpen,
                    "ゲームのフォルダー（任意）",
                    self.path_row("browse-dir", true, &self.dir, cx),
                    cx,
                )
                .id("form-dir-field")
                .tooltip(tooltip(
                    "この中のexeが動いている間も、プレイとして記録します",
                )),
            )
            .child(field(
                Icon::Image,
                "カバー画像（任意）",
                self.path_row("browse-cover", false, &self.cover, cx),
                cx,
            ))
    }
}

// ---- プレイ記録の手動追加 ----

struct SessionForm {
    library: Entity<Library>,
    game_id: i64,
    date: NaiveDate,
    time: Entity<TextInput>,
    hours: Entity<TextInput>,
    minutes: Entity<TextInput>,
    memo: Entity<TextInput>,
    error: Option<&'static str>,
}

pub(super) fn open_session_form(
    library: Entity<Library>,
    game_id: i64,
    date: NaiveDate,
    window: &mut Window,
    cx: &mut App,
) {
    let start = now() - 3600;
    // 0時台に今日の分を加えるときは、1時間前は昨日になる。
    let date = match date == day_of(now()) {
        true => day_of(start),
        false => date,
    };
    let start = format_date_time(start);
    let (_, time) = start.split_once(' ').unwrap_or_default();
    let form = SessionForm {
        library,
        game_id,
        date,
        time: text_input("form-time", "開始時刻", time, window, cx),
        hours: text_input("form-hours", "時間", "1", window, cx),
        minutes: text_input("form-minutes", "分", "0", window, cx),
        memo: text_input("form-memo", "メモ", "", window, cx),
        error: None,
    };
    let form = cx.new(|_| form);
    open_dialog(form, window, cx);
}

impl SessionForm {
    fn save(&self, cx: &mut Context<Self>) -> Result<(), Rejected<SessionField>> {
        let number = |input: &Entity<TextInput>| match input.read(cx).text().trim() {
            "" => Ok(0),
            text => text.parse::<u16>().map(i64::from).map_err(|_| {
                let message = "プレイ時間は半角数字で入力してください";
                Rejected::Wrong(SessionField::Duration, message)
            }),
        };
        let date = self.date.format("%Y/%m/%d");
        let started_at = parse_date_time(&format!("{date} {}", self.time.read(cx).text().trim()));
        let input = SessionInput {
            started_at: started_at.ok_or(Rejected::Wrong(
                SessionField::Start,
                "開始時刻は 21:30 の形で入力してください",
            ))?,
            seconds: (number(&self.hours)? * 60 + number(&self.minutes)?) * 60,
            memo: self.memo.read(cx).text().trim().to_owned(),
        };
        let id = self.game_id;
        self.library
            .update(cx, |library, cx| library.add_session(id, &input, cx))
    }

    fn input(&self, field: SessionField) -> Entity<TextInput> {
        match field {
            SessionField::Start => self.time.clone(),
            SessionField::Duration => self.hours.clone(),
        }
    }
}

impl Form for SessionForm {
    const WIDTH: f32 = 400.;

    fn title(&self) -> SharedString {
        "プレイ記録を追加".into()
    }

    fn submit_label(&self) -> SharedString {
        "追加".into()
    }

    fn submit_icon(&self) -> Icon {
        Icon::Add
    }

    fn error(&self) -> Option<SharedString> {
        self.error.map(Into::into)
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.hours.focus_handle(cx))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let result = self.save(cx);
        self.error = focus_wrong_field(result, |field| self.input(field), window, cx);
        self.error.is_none()
    }
}

impl Render for SessionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let date = date_button(
            "form-date",
            self.date,
            move |date, _, cx| {
                view.update(cx, |this, cx| {
                    this.date = date;
                    cx.notify();
                });
            },
            cx,
        );
        let started_at = h_flex()
            .gap_2()
            .child(div().w(px(160.)).child(date))
            .child(div().w(px(80.)).child(self.time.clone()));
        let duration = h_flex()
            .gap_2()
            .child(div().w(px(64.)).child(self.hours.clone()))
            .child("時間")
            .child(div().w(px(64.)).child(self.minutes.clone()))
            .child("分");
        v_flex()
            .gap_4()
            .child(field(Icon::Calendar, "開始日時", started_at, cx))
            .child(field(Icon::Clock, "プレイ時間", duration, cx))
            .child(field(Icon::Note, "メモ（任意）", self.memo.clone(), cx))
    }
}
