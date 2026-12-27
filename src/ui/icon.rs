//! Fluent UI System Icons (Microsoft、MITライセンス)。実行ファイルに埋め込む。

use std::borrow::Cow;
use std::cell::Cell;

use gpui::{AssetSource, Result, SharedString, Styled as _, Svg, px, svg};

macro_rules! icons {
    (
        both { $($name:ident => $file:literal),* $(,)? }
        filled { $($solid:ident => $solid_file:literal),* $(,)? }
    ) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name,)* $($solid),* }

        impl Icon {
            fn path(self, filled: bool) -> &'static str {
                match (self, filled) {
                    $((Icon::$name, false) => concat!("icons/", $file, "_regular.svg"),)*
                    $((Icon::$name, true) => concat!("icons/", $file, "_filled.svg"),)*
                    $((Icon::$solid, _) => concat!("icons/", $solid_file, "_filled.svg"),)*
                }
            }
        }

        fn load(path: &str) -> Option<&'static [u8]> {
            macro_rules! read {
                ($path:expr) => { Some(include_bytes!(concat!("../../assets/icons/", $path))) };
            }
            match path {
                $(concat!("icons/", $file, "_regular.svg") => read!(concat!($file, "_regular.svg")),)*
                $(concat!("icons/", $file, "_filled.svg") => read!(concat!($file, "_filled.svg")),)*
                $(concat!("icons/", $solid_file, "_filled.svg") => {
                    read!(concat!($solid_file, "_filled.svg"))
                })*
                _ => None,
            }
        }
    };
}

icons! {
    // 線と塗りの両方があり、どちらを使うかはスタイルで決まる。
    both {
        Add => "add",
        Apps => "apps_list",
        ArrowDownload => "arrow_download",
        ArrowLeft => "arrow_left",
        ArrowSync => "arrow_sync",
        Bookmark => "bookmark",
        Building => "building",
        Calendar => "calendar_ltr",
        CalendarAdd => "calendar_add",
        Certificate => "certificate",
        Checkmark => "checkmark",
        CheckmarkOutline => "checkmark_circle",
        ChevronDown => "chevron_down",
        ChevronLeft => "chevron_left",
        ChevronRight => "chevron_right",
        ChevronUp => "chevron_up",
        CircleHint => "circle_hint",
        ClipboardPaste => "clipboard_paste",
        Clock => "clock",
        CloudDownload => "cloud_arrow_down",
        Code => "code",
        Color => "color",
        Copy => "copy",
        Cut => "cut",
        Database => "database",
        Delete => "delete",
        Desktop => "desktop",
        Disconnect => "plug_disconnected",
        Dismiss => "dismiss",
        DragHandle => "re_order_dots_vertical",
        Edit => "edit",
        Filter => "filter",
        Flag => "flag",
        FolderOpen => "folder_open",
        Games => "xbox_controller",
        Grid => "grid",
        Histogram => "data_histogram",
        History => "history",
        Image => "image",
        Images => "image_multiple",
        Info => "info",
        Key => "key",
        Library => "library",
        Link => "link",
        List => "text_bullet_list",
        More => "more_horizontal",
        Movies => "movies_and_tv",
        Note => "note",
        Open => "open",
        PaintBrush => "paint_brush",
        Person => "person",
        Pin => "pin",
        Prohibited => "prohibited",
        Save => "save",
        Search => "search",
        Settings => "settings",
        SortTitle => "text_sort_ascending",
        Sparkle => "sparkle",
        Star => "star",
        Subtract => "subtract",
        Title => "text_t",
        ZoomFit => "zoom_fit",
    }
    // 意味や状態を示すので、いつも塗りつぶす。
    filled {
        CaretDown => "caret_down",
        CheckmarkCircle => "checkmark_circle",
        ErrorCircle => "error_circle",
        GamesFilled => "xbox_controller",
        InfoFilled => "info",
        MoviesFilled => "movies_and_tv",
        PauseCircle => "pause_circle",
        Play => "play",
        PlayCircle => "play_circle",
        SettingsFilled => "settings",
        StarFilled => "star",
        StarHalf => "star_half",
        Trophy => "trophy",
    }
}

thread_local! {
    /// 塗りつぶしたほうを使うか。アイコンはどの部品からも `cx` なしで作れるように、
    /// 画面のスレッドに1つだけ覚えておく。
    static FILLED: Cell<bool> = const { Cell::new(false) };
}

/// スタイルを変えたときに呼ぶ。
pub fn use_filled(filled: bool) {
    FILLED.set(filled);
}

/// 色は親の文字色ではなく、`text_color` で指定する。
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg()
        .path(icon.path(FILLED.get()))
        .size(px(size))
        .flex_shrink_0()
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(load(path).map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
