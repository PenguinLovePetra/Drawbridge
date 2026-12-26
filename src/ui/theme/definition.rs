//! 様式と配色の定義ファイル。書き方は `assets/themes` の `soft.toml` と `colors.toml` にある。
//!
//! 様式は形だけ、配色は色だけを持つ。どの組み合わせでも使える。

use std::sync::LazyLock;

use gpui::Rgba;
use serde::Deserialize;

/// 埋め込む様式。設定の一覧にも、この順に並ぶ。
const STYLE_FILES: &[&str] = &[
    include_str!("../../../assets/themes/soft.toml"),
    include_str!("../../../assets/themes/signal.toml"),
];

const COLORS_FILE: &str = include_str!("../../../assets/themes/colors.toml");

/// 「Windowsに合わせる」を選んだときに、設定に保存する値。
pub const SYSTEM: &str = "system";

/// 「〜風のUI」1つ分。部品はここにある値だけを使って、形を決める。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub key: String,
    pub name: String,
    pub font: Fonts,
    pub radius: Radius,
    pub surface: Surface,
    pub indicator: Indicator,
    pub motion: Motion,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fonts {
    pub body: Vec<String>,
    pub display: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radius {
    pub small: f32,
    pub control: f32,
    pub card: f32,
    pub flyout: f32,
    pub dialog: f32,
    pub cover: f32,
    pub pill: f32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub shadow: f32,
    pub corners: Corners,
    pub backdrop: Backdrop,
    pub heading_mark: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    Plain,
    Brackets,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    Plain,
    Grid,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Indicator {
    pub width: f32,
    pub length: f32,
    pub rounded: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub speed: f32,
    pub bounce: f32,
}

/// 配色1つ分。`Option` の色は、書かなければ明るいか暗いかに合わせて決まる。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub key: String,
    pub name: String,
    pub dark: bool,
    pub page: Rgba,
    pub card: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    /// ページやカードの上に、文字として置くアクセントカラー。
    pub accent_text: Rgba,
    /// アクセントカラーの上に置く文字と記号。
    pub accent_ink: Option<Rgba>,
    /// 選ばれている項目の下に敷く色。
    pub accent_soft: Option<Rgba>,
    /// 選択を示す線や、進捗の棒。
    pub mark: Option<Rgba>,
    /// ボタンや溝の面にする、薄く重ねる色のもと。
    pub ink: Option<Rgba>,
    /// カードの輪郭。
    pub stroke: Option<Rgba>,
    pub flyout: Option<Rgba>,
    /// 背景が明るくても暗くても、上の文字は白い。
    pub tooltip: Option<Rgba>,
    pub success: Option<Rgba>,
    pub critical: Option<Rgba>,
    pub star: Option<Rgba>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Colors {
    #[serde(rename = "palette")]
    palettes: Vec<Palette>,
}

/// 中身は実行ファイルに埋め込まれていて、`cargo test` でも必ず読むので、実行中には失敗しない。
fn parse<T: serde::de::DeserializeOwned>(file: &str) -> T {
    toml::from_str(file).unwrap_or_else(|error| panic!("テーマの定義: {error}"))
}

static STYLES: LazyLock<Vec<Style>> =
    LazyLock::new(|| STYLE_FILES.iter().map(|file| parse(file)).collect());
static PALETTES: LazyLock<Vec<Palette>> = LazyLock::new(|| parse::<Colors>(COLORS_FILE).palettes);

pub fn styles() -> &'static [Style] {
    &STYLES
}

pub fn palettes() -> &'static [Palette] {
    &PALETTES
}

/// 知らない値なら、最初の様式。
pub fn style(key: &str) -> &'static Style {
    let found = styles().iter().find(|style| style.key == key);
    found.unwrap_or(&styles()[0])
}

/// 選んでいる配色の `key` と、その中身。知らない値は「Windowsに合わせる」として扱う。
pub fn palette(key: &str, dark: bool) -> (&'static str, &'static Palette) {
    match palettes().iter().find(|palette| palette.key == key) {
        Some(palette) => (&palette.key, palette),
        None => (SYSTEM, automatic(dark)),
    }
}

/// Windowsがライトかダークかに合わせた配色。
pub fn automatic(dark: bool) -> &'static Palette {
    let found = palettes().iter().find(|palette| palette.dark == dark);
    found.unwrap_or(&palettes()[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_unique_and_lead_back_to_themselves() {
        for found in styles() {
            assert!(!found.font.body.is_empty(), "{}", found.name);
            assert!(std::ptr::eq(style(&found.key), found), "{}", found.key);
        }
        for found in palettes() {
            assert_ne!(found.key, SYSTEM);
            let (key, chosen) = palette(&found.key, true);
            assert!(std::ptr::eq(chosen, found), "{key} が重なっている");
        }
        // 前のバージョンで保存した値が、いまも使える。
        for key in ["light", "light-red", "yellow", "dark"] {
            assert_eq!(palette(key, true).0, key);
        }
        assert_eq!(style("消えた様式").key, styles()[0].key);
        assert_eq!(palette("消えた配色", true).0, SYSTEM);
    }

    #[test]
    fn the_automatic_color_follows_windows() {
        for dark in [true, false] {
            assert_eq!(palette(SYSTEM, dark).1.dark, dark);
        }
    }
}
