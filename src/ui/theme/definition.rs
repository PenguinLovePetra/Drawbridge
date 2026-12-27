//! スタイルの定義ファイル。書き方は `assets/themes/soft.toml` にある。
//!
//! 色はスタイルが自分で持つ。ほかのスタイルの色とは組み合わせないので、スタイルを増やしても、
//! 確かめる見た目は、そのスタイルの色の数だけ増える。

use std::sync::LazyLock;

use gpui::Rgba;
use serde::Deserialize;

/// 埋め込む様式。設定の一覧にも、この順に並ぶ。
const STYLE_FILES: &[&str] = &[
    include_str!("../../../assets/themes/soft.toml"),
    include_str!("../../../assets/themes/signal.toml"),
    include_str!("../../../assets/themes/glass.toml"),
];

/// 「Windowsに合わせる」を選んだときに、設定に保存する値。
pub const SYSTEM: &str = "system";

/// 「〜風のUI」1つ分。部品はここにある値だけを使って、形を決める。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub key: String,
    pub name: String,
    pub icons: Icons,
    pub buttons: Buttons,
    pub board: BoardLook,
    pub font: Fonts,
    pub radius: Radius,
    pub surface: Surface,
    pub indicator: Indicator,
    pub motion: Motion,
    #[serde(rename = "palette")]
    pub palettes: Vec<Palette>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Icons {
    /// 線で描く。
    Regular,
    /// 塗りつぶす。
    Filled,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Buttons {
    /// 名前の前にアイコンを置く。
    Plain,
    /// 大事なボタンは二重の輪郭で囲み、右端の丸にアイコンを入れる。
    Badge,
}

/// ボードの地と、貼るもの、結ぶものの見た目。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardLook {
    /// 点の並ぶ地に、傾いた紙を画びょうで留め、たるんだ紐で結ぶ。
    Paper,
    /// 測量図の地に、まっすぐな札を置き、直角に曲がる線でつなぐ。
    Panel,
    /// すりガラスの札を浮かべ、光の線でつなぐ。
    Glass,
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
    pub button: f32,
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
    pub trim: Trim,
}

/// 地、見出し、カードの飾り。
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trim {
    Plain,
    /// 測量図のような、方眼と等高線と目印。
    Survey,
    /// 光の波の壁紙と、それを曲げて映すガラス。
    Glass,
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
    pub kind: MotionKind,
    pub speed: f32,
    pub bounce: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotionKind {
    /// ばねのように弾み、浮き上がる。
    Spring,
    /// 弾まずに、端から走査するように現れる。
    Scan,
    /// 水滴のように伸び縮みし、光を受けて現れる。
    Liquid,
}

/// スタイルの中の、配色1つ分。`Option` の色は、書かなければ明るいか暗いかに合わせて決まる。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub key: String,
    pub name: String,
    pub dark: bool,
    /// ウィンドウの後ろを透かして、すりガラスのようにぼかす。値は、上に敷く `page` の濃さ。
    /// 後ろが真っ白でも読める濃さにする。ガラスのスタイルでだけ使う。
    pub through: Option<f32>,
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
    /// ふつうのボタンと入力欄の面。書かなければ、`ink` を薄く重ねる。
    pub button: Option<Rgba>,
    /// 切り替えの中を滑るつまみと、その上の文字。
    pub thumb: Option<Rgba>,
    pub thumb_text: Option<Rgba>,
    /// サイドバー。書かなければ、カードと同じ色になる。
    pub rail: Option<Rgba>,
    pub rail_text: Option<Rgba>,
    pub rail_text_secondary: Option<Rgba>,
    /// ボードの地。
    pub board: Option<Rgba>,
}

/// 中身は実行ファイルに埋め込まれていて、`cargo test` でも必ず読むので、実行中には失敗しない。
static STYLES: LazyLock<Vec<Style>> = LazyLock::new(|| {
    let parse = |file| toml::from_str(file).unwrap_or_else(|error| panic!("テーマの定義: {error}"));
    STYLE_FILES.iter().copied().map(parse).collect()
});

pub fn styles() -> &'static [Style] {
    &STYLES
}

/// 知らない値なら、最初のスタイル。
pub fn style(key: &str) -> &'static Style {
    let found = styles().iter().find(|style| style.key == key);
    found.unwrap_or(&styles()[0])
}

impl Style {
    /// 選んでいる配色の `key` と、その中身。このスタイルにない値は「Windowsに合わせる」として扱う。
    /// 合わせようがなければ、最初の配色になる。
    pub fn palette(&'static self, key: &str, dark: bool) -> (&'static str, &'static Palette) {
        let chosen = self.palettes.iter().find(|palette| palette.key == key);
        let chosen = chosen.or((!self.follows_system()).then(|| &self.palettes[0]));
        match chosen {
            Some(palette) => (&palette.key, palette),
            None => (SYSTEM, self.automatic(dark)),
        }
    }

    /// 「Windowsに合わせる」を選べるか。明るい色と暗い色の、両方がいる。
    pub fn follows_system(&self) -> bool {
        let has = |dark| self.palettes.iter().any(|palette| palette.dark == dark);
        has(true) && has(false)
    }

    /// Windowsがライトかダークかに合わせた配色。片方しかないスタイルでは、いつもそれを使う。
    pub fn automatic(&self, dark: bool) -> &Palette {
        let found = self.palettes.iter().find(|palette| palette.dark == dark);
        found.unwrap_or(&self.palettes[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_unique_and_lead_back_to_themselves() {
        for found in styles() {
            assert!(!found.font.body.is_empty(), "{}", found.name);
            assert!(std::ptr::eq(style(&found.key), found), "{}", found.key);
            for color in &found.palettes {
                assert_ne!(color.key, SYSTEM);
                let (key, chosen) = found.palette(&color.key, true);
                assert!(std::ptr::eq(chosen, color), "{key} が重なっている");
            }
            for (dark, key) in [(true, "消えた配色"), (false, SYSTEM)] {
                let (chosen, palette) = found.palette(key, dark);
                match found.follows_system() {
                    true => assert_eq!((chosen, palette.dark), (SYSTEM, dark), "{}", found.name),
                    false => assert_eq!(chosen, found.palettes[0].key),
                }
            }
        }
        assert_eq!(style("消えたスタイル").key, styles()[0].key);
        // 前のバージョンで保存した値が、いまも使える。
        for (key, color) in [
            ("soft", "light-red"),
            ("soft", "dark"),
            ("signal", "yellow"),
        ] {
            assert_eq!(style(key).palette(color, true).0, color);
        }
        // なくした配色を選んでいた人にも、残っている配色を見せる。
        assert_eq!(style("signal").palette("dark", true).0, "yellow");
    }
}
