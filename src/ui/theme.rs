//! いま使っている見た目。スタイルの定義ファイル (`assets/themes`) から作る。
//! 部品は、角の丸みや影や色を自分では決めず、ここにある値を使う。

mod definition;

#[cfg(test)]
pub use definition::style;
pub use definition::{BoardLook, Palette, Radius, SYSTEM, Style, styles};

use gpui::{
    App, BoxShadow, Font, FontFallbacks, FontWeight, Global, Hsla, Rgba, Styled, Window,
    WindowAppearance, WindowBackgroundAppearance, black, font, px, rgb, rgba, white,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

use self::definition::{Buttons, Icons, MotionKind, Trim};
use super::effects::transparency_enabled;
use super::icon;
use crate::domain::Settings;

/// ウィンドウ操作ボタンの記号用。Windows 10には後者だけがある。
pub const SYMBOL_FONT: &str = "Segoe Fluent Icons";
pub const SYMBOL_FONT_FALLBACK: &str = "Segoe MDL2 Assets";

#[derive(Clone)]
pub struct Theme {
    /// 設定で選んでいる色。配色の `key` か、「Windowsに合わせる」の値。
    pub color: &'static str,
    pub dark: bool,
    pub style: &'static Style,
    /// よく使うので、`style` から写しておく。
    pub radius: Radius,
    pub font: Font,
    /// 見出しと大きな数字。
    pub display: Font,

    pub page: Hsla,
    /// ウィンドウの後ろを透かすときの、`page` の濃さ。
    pub through: Option<f32>,
    /// ページの地の模様。
    pub pattern: Hsla,
    pub card: Hsla,
    pub stroke: Hsla,
    pub flyout: Hsla,
    pub smoke: Hsla,
    pub tooltip: Hsla,

    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_disabled: Hsla,

    /// ボタンと入力欄の面。
    pub button: Hsla,
    pub button_hover: Hsla,
    pub button_pressed: Hsla,
    /// カードやページの上で、マウスに返事をする面。
    pub control: Hsla,
    pub control_hover: Hsla,
    /// 選択肢の溝と、その中を滑るつまみ。
    pub track: Hsla,
    pub thumb: Hsla,
    pub thumb_text: Hsla,
    /// スライダーの溝や、チェックのない四角の枠。
    pub groove: Hsla,
    pub divider: Hsla,

    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_text: Hsla,
    /// アクセントカラーの上に置く文字と記号。
    pub accent_ink: Hsla,
    /// 選ばれている項目の下に敷く、淡いアクセントカラー。
    pub accent_soft: Hsla,
    /// 選択を示す線や、進捗の棒。
    pub mark: Hsla,
    pub selection: Hsla,
    pub success: Hsla,
    pub critical: Hsla,
    pub critical_fill: Hsla,
    pub star: Hsla,

    /// サイドバーと、その上の文字。
    pub rail: Hsla,
    pub rail_text: Hsla,
    pub rail_text_secondary: Hsla,
    /// ボードの地と、そこに並ぶ点や線。
    pub board: Hsla,
    pub board_ink: Hsla,
}

impl Global for Theme {}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

impl Theme {
    /// `installed` は、PCに入っているフォントの名前。
    pub fn new(
        style: &'static Style,
        color_key: &'static str,
        palette: &Palette,
        installed: &[String],
    ) -> Theme {
        let dark = palette.dark;
        let color = |hex: u32| Hsla::from(rgba(hex));
        let pick = |light: u32, night: u32| color(if dark { night } else { light });
        let given = |given: Option<Rgba>, or: Hsla| given.map_or(or, Hsla::from);
        let accent = Hsla::from(palette.accent);
        // 面の色は、1つの色を薄く重ねて作る。HDRで明るい側がつぶれても差が残る濃さにしている。
        let ink = given(palette.ink, pick(0x1f2a44ff, 0xffffffff));
        let tint = |light: f32, night: f32| ink.opacity(if dark { night } else { light });
        let (page, card) = (Hsla::from(palette.page), Hsla::from(palette.card));
        let (text, text_secondary) = (palette.text.into(), palette.text_secondary.into());
        let control = [tint(0.1, 0.09), tint(0.17, 0.16), tint(0.23, 0.22)];
        let button = match palette.button {
            Some(button) => {
                let button = Hsla::from(button);
                [
                    button,
                    button.blend(tint(0.1, 0.1)),
                    button.blend(tint(0.18, 0.18)),
                ]
            }
            None => control,
        };
        Theme {
            color: color_key,
            dark,
            style,
            radius: style.radius,
            font: pick_font(&style.font.body, installed),
            display: pick_font(&style.font.display, installed),
            page,
            through: palette.through,
            pattern: tint(0.055, 0.05),
            card,
            // 明るいテーマでは影だけで輪郭が分かる。
            stroke: given(palette.stroke, pick(0x00000000, 0xffffff14)),
            flyout: given(palette.flyout, pick(0xffffffff, 0x272c35ff)),
            smoke: pick(0x14181f5c, 0x000000a6),
            tooltip: given(palette.tooltip, pick(0x15181dff, 0x3a404dff)),
            text,
            text_secondary,
            // 後ろの色が場所ごとに違うガラスでは、灰色は濁って見える。
            text_disabled: match style.surface.trim {
                Trim::Glass => ink.opacity(0.42),
                Trim::Plain | Trim::Survey => pick(0x9aa0abff, 0x646c79ff),
            },
            button: button[0],
            button_hover: button[1],
            button_pressed: button[2],
            control: control[0],
            control_hover: control[1],
            track: tint(0.1, 0.07),
            thumb: given(palette.thumb, pick(0xffffffff, 0x3b424fff)),
            thumb_text: given(palette.thumb_text, text),
            groove: tint(0.2, 0.19),
            divider: tint(0.1, 0.08),
            accent,
            accent_hover: palette.accent_hover.into(),
            accent_text: palette.accent_text.into(),
            accent_ink: given(palette.accent_ink, white()),
            accent_soft: given(
                palette.accent_soft,
                accent.opacity(if dark { 0.24 } else { 0.14 }),
            ),
            mark: given(palette.mark, accent),
            selection: accent.opacity(if dark { 0.5 } else { 0.3 }),
            success: given(palette.success, pick(0x076b41ff, 0x3fcf8eff)),
            critical: given(palette.critical, pick(0xb8222dff, 0xff8088ff)),
            critical_fill: color(0xd4353cff),
            star: given(palette.star, pick(0xf59a0bff, 0xffb937ff)),
            rail: given(palette.rail, card),
            rail_text: given(palette.rail_text, text),
            rail_text_secondary: given(palette.rail_text_secondary, text_secondary),
            // 地より少し明るくして、上に置いた紙の影が見えるようにする。
            board: given(palette.board, page.blend(card.opacity(0.5))),
            board_ink: tint(0.27, 0.22),
        }
    }

    /// 方眼や等高線で飾るスタイルか。
    pub fn is_survey(&self) -> bool {
        self.style.surface.trim == Trim::Survey
    }

    /// 面をガラスにするスタイルか。
    pub fn is_glass(&self) -> bool {
        self.style.surface.trim == Trim::Glass
    }

    /// ウィンドウの一番下に敷く色。
    pub fn ground(&self) -> Hsla {
        self.page.opacity(self.through.unwrap_or(1.))
    }

    /// 水滴のように動くスタイルか。
    pub fn flows(&self) -> bool {
        self.style.motion.kind == MotionKind::Liquid
    }

    /// 弾まずに、走査するように動くスタイルか。
    pub fn scans(&self) -> bool {
        self.style.motion.kind == MotionKind::Scan
    }

    pub fn has_solid_icons(&self) -> bool {
        self.style.icons == Icons::Filled
    }

    pub fn has_badges(&self) -> bool {
        self.style.buttons == Buttons::Badge
    }

    /// ページに直接置くボタンの面。ボタンの色が透けているスタイルでは、カードと同じにする。
    pub fn button_if_solid(&self) -> Hsla {
        match self.button.a < 1. {
            true => self.card,
            false => self.button,
        }
    }

    pub fn shade(&self) -> Shade {
        Shade {
            dark: self.dark,
            strength: self.style.surface.shadow,
        }
    }

    pub fn shadow(&self, elevation: f32) -> Vec<BoxShadow> {
        self.shade().at(elevation)
    }

    /// ボードの枠の影。ガラスでは奥まった面なので、落とさない。落とすと、透けた地が暗くなる。
    pub fn board_shadow(&self, elevation: f32) -> Vec<BoxShadow> {
        match self.is_glass() {
            true => Vec::new(),
            false => self.shadow(elevation),
        }
    }

    /// 操作の対象を示す枠。内向きの影なので、配置はずれない。
    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        ring(self.accent_text)
    }

    /// サイドバーの上での `focus_ring`。
    pub fn rail_ring(&self) -> Vec<BoxShadow> {
        ring(match self.rail == self.card {
            true => self.accent_text,
            false => self.rail_text,
        })
    }
}

/// 入っている最初のフォント。残りは、そのフォントにない文字を補うのに使う。
fn pick_font(names: &[String], installed: &[String]) -> Font {
    let mut names = names
        .iter()
        .filter(|name| installed.contains(name))
        .cloned();
    let first = names.next().unwrap_or_else(|| "Yu Gothic UI".to_owned());
    Font {
        fallbacks: Some(FontFallbacks::from_fonts(names.collect())),
        ..font(first)
    }
}

/// 影の濃さ。動きの途中のように、テーマに触れない場所へ持っていける。
#[derive(Clone, Copy)]
pub struct Shade {
    pub dark: bool,
    pub strength: f32,
}

impl Shade {
    /// 浮いている面の影。縁に落ちる影、近くの影、広がる影を重ねる。数字が大きいほど高い。
    pub fn at(self, elevation: f32) -> Vec<BoxShadow> {
        let (ink, layers) = match self.dark {
            true => (black(), [0.4, 0.34, 0.5]),
            // 真っ黒ではなく紺にすると、地のグレーが汚れて見えない。
            false => (Hsla::from(rgb(0x101a33)), [0.14, 0.12, 0.2]),
        };
        let [edge, near, far] = layers.map(|opacity| ink.opacity(opacity * self.strength));
        vec![
            BoxShadow::new(px(0.), px(1.), edge).blur_radius(px(2.5)),
            BoxShadow::new(px(0.), px(elevation * 0.25), near).blur_radius(px(elevation * 0.7)),
            BoxShadow::new(px(0.), px(elevation * 0.8), far)
                .blur_radius(px(elevation * 2.))
                .spread_radius(px(elevation * -0.2)),
        ]
    }
}

pub fn ring(color: Hsla) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(0.), color)
            .spread_radius(px(2.))
            .inset(),
    ]
}

/// 保存してある設定と、いまのWindowsの設定から、テーマを作る。
pub fn set_theme(settings: &Settings, cx: &mut App) {
    let dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let style = definition::style(&settings.style);
    let (color, palette) = style.palette(settings.color_of(&style.key), dark);
    let installed = cx.text_system().all_font_names();
    let mut theme = Theme::new(style, color, palette, &installed);
    // Windowsで切ってあると、後ろがぼけない。
    theme.through = theme.through.filter(|_| transparency_enabled());
    icon::use_filled(theme.has_solid_icons());
    cx.set_global(theme);
    cx.refresh_windows();
}

/// ウィンドウの枠と、後ろを透かすかどうかを、テーマに合わせる。
pub fn apply_to_window(window: &Window, cx: &App) {
    window.set_background_appearance(match theme(cx).through {
        Some(_) => WindowBackgroundAppearance::Blurred,
        None => WindowBackgroundAppearance::Opaque,
    });
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::Win32(handle) = handle.as_raw() {
        let dark = i32::from(theme(cx).dark);
        // SAFETY: 生きているウィンドウのハンドルと、呼び出しの間有効な4バイトの値を渡している。
        // 失敗しても枠の色が変わらないだけなので、結果は見ない。
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                size_of::<i32>() as u32,
            );
        }
    }
}

/// 文字の大きさの段階。
pub trait TextRamp: Styled + Sized {
    fn caption(self) -> Self {
        self.text_size(px(12.)).line_height(px(16.))
    }

    fn body(self) -> Self {
        self.text_size(px(14.)).line_height(px(20.))
    }

    fn body_strong(self) -> Self {
        self.body().font_weight(FontWeight::BOLD)
    }

    fn subtitle(self) -> Self {
        self.text_size(px(18.))
            .line_height(px(26.))
            .font_weight(FontWeight::BOLD)
    }

    fn title(self) -> Self {
        self.text_size(px(22.))
            .line_height(px(30.))
            .font_weight(FontWeight::BOLD)
    }
}

impl<T: Styled> TextRamp for T {}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAGのコントラスト比。
    fn contrast(front: Hsla, back: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let color = color.to_rgb();
            let linear = |value: f32| match value {
                value if value <= 0.04045 => value / 12.92,
                value => ((value + 0.055) / 1.055).powf(2.4),
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        let (a, b) = (luminance(back.blend(front)), luminance(back));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_in_every_theme() {
        for style in styles() {
            for palette in &style.palettes {
                check_palette(style, palette);
            }
        }
    }

    fn check_palette(style: &'static Style, palette: &Palette) {
        let theme = Theme::new(style, SYSTEM, palette, &[]);
        let check = |what: &str, front: Hsla, back: Hsla, least: f32| {
            let ratio = contrast(front, back);
            let name = &palette.name;
            assert!(ratio >= least, "{name}の{what}: {ratio:.2} < {least}");
        };
        let track = theme.page.blend(theme.track);
        check("溝の上の文字", theme.text, track, 4.5);
        check("溝の上の補足", theme.text_secondary, track, 4.5);
        let soft = theme.card.blend(theme.accent_soft);
        check("選んだ項目", theme.accent_text, soft, 4.5);
        for (place, back) in [
            ("ページ", theme.page),
            ("カード", theme.card),
            ("メニュー", theme.flyout),
        ] {
            for (kind, front) in [
                ("文字", theme.text),
                ("補足", theme.text_secondary),
                ("アクセント", theme.accent_text),
                ("警告", theme.critical),
                ("成功", theme.success),
            ] {
                check(&format!("{place}の{kind}"), front, back, 4.5);
            }
        }
        check("サイドバーの文字", theme.rail_text, theme.rail, 4.5);
        check(
            "サイドバーの補足",
            theme.rail_text_secondary,
            theme.rail,
            4.5,
        );
        check(
            "ボタンの文字",
            theme.text,
            theme.card.blend(theme.button),
            4.5,
        );
        check("つまみの文字", theme.thumb_text, theme.thumb, 4.5);
        check("選択の線", theme.mark, theme.card, 3.);
        check("削除ボタン", white(), theme.critical_fill, 4.5);
        check("ヒント", white(), theme.tooltip, 4.5);
        // Airbnbのピンクは明るいので、上に載せるのは太い文字と記号だけにしている。
        check("アクセントの上", theme.accent_ink, theme.accent, 3.);
        check("アクセントの上", theme.accent_ink, theme.accent_hover, 3.);
        // HDRのモニターでは、およそ #EB より明るい色がどれも同じ白になる。
        if !palette.dark {
            assert!(theme.page.l < 0.92, "{}の地が明るすぎる", palette.name);
        }
        let hover = contrast(theme.card.blend(theme.control), theme.card);
        assert!(hover > 1.15, "{}のホバーが見えない: {hover}", palette.name);
    }
}
