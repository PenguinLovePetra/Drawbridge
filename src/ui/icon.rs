//! Fluent UI System Icons (Microsoft、MITライセンス)。実行ファイルに埋め込む。

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString, Styled as _, Svg, px, svg};

macro_rules! icons {
    ($($name:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            fn path(self) -> &'static str {
                match self { $(Icon::$name => concat!("icons/", $file)),* }
            }
        }

        fn load(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file) => {
                    Some(include_bytes!(concat!("../../assets/icons/", $file)))
                })*
                _ => None,
            }
        }
    };
}

icons! {
    Add => "add_regular.svg",
    Apps => "apps_list_regular.svg",
    ArrowDownload => "arrow_download_regular.svg",
    ArrowLeft => "arrow_left_regular.svg",
    ArrowSync => "arrow_sync_regular.svg",
    Bookmark => "bookmark_regular.svg",
    Building => "building_regular.svg",
    Calendar => "calendar_ltr_regular.svg",
    CalendarAdd => "calendar_add_regular.svg",
    Certificate => "certificate_regular.svg",
    Checkmark => "checkmark_regular.svg",
    CheckmarkCircle => "checkmark_circle_filled.svg",
    CheckmarkOutline => "checkmark_circle_regular.svg",
    ChevronDown => "chevron_down_regular.svg",
    ChevronLeft => "chevron_left_regular.svg",
    ChevronRight => "chevron_right_regular.svg",
    ChevronUp => "chevron_up_regular.svg",
    CircleHint => "circle_hint_regular.svg",
    ClipboardPaste => "clipboard_paste_regular.svg",
    Clock => "clock_regular.svg",
    CloudDownload => "cloud_arrow_down_regular.svg",
    Code => "code_regular.svg",
    Color => "color_regular.svg",
    Copy => "copy_regular.svg",
    Cut => "cut_regular.svg",
    Database => "database_regular.svg",
    Delete => "delete_regular.svg",
    Desktop => "desktop_regular.svg",
    Disconnect => "plug_disconnected_regular.svg",
    Dismiss => "dismiss_regular.svg",
    DragHandle => "re_order_dots_vertical_regular.svg",
    Edit => "edit_regular.svg",
    ErrorCircle => "error_circle_filled.svg",
    Filter => "filter_regular.svg",
    Flag => "flag_regular.svg",
    FolderOpen => "folder_open_regular.svg",
    Games => "xbox_controller_regular.svg",
    GamesFilled => "xbox_controller_filled.svg",
    Grid => "grid_regular.svg",
    Histogram => "data_histogram_regular.svg",
    History => "history_regular.svg",
    Image => "image_regular.svg",
    Images => "image_multiple_regular.svg",
    Info => "info_regular.svg",
    InfoFilled => "info_filled.svg",
    Key => "key_regular.svg",
    Library => "library_regular.svg",
    Link => "link_regular.svg",
    List => "text_bullet_list_regular.svg",
    More => "more_horizontal_regular.svg",
    Movies => "movies_and_tv_regular.svg",
    MoviesFilled => "movies_and_tv_filled.svg",
    Note => "note_regular.svg",
    Open => "open_regular.svg",
    PaintBrush => "paint_brush_regular.svg",
    PauseCircle => "pause_circle_filled.svg",
    Person => "person_regular.svg",
    Pin => "pin_regular.svg",
    Play => "play_filled.svg",
    PlayCircle => "play_circle_filled.svg",
    Prohibited => "prohibited_regular.svg",
    Save => "save_regular.svg",
    Search => "search_regular.svg",
    Settings => "settings_regular.svg",
    SettingsFilled => "settings_filled.svg",
    SortTitle => "text_sort_ascending_regular.svg",
    Sparkle => "sparkle_regular.svg",
    Star => "star_regular.svg",
    StarFilled => "star_filled.svg",
    StarHalf => "star_half_filled.svg",
    Subtract => "subtract_regular.svg",
    Title => "text_t_regular.svg",
    Trophy => "trophy_filled.svg",
    ZoomFit => "zoom_fit_regular.svg",
}

/// 色は親の文字色ではなく、`text_color` で指定する。
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg().path(icon.path()).size(px(size)).flex_shrink_0()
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
