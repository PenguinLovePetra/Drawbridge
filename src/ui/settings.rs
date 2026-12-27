//! 設定ページ。変更はすぐに反映して保存する。

use gpui::{
    Context, Div, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    linear_color_stop, linear_gradient, px,
};

use super::PAGE_MARGIN;
use super::components::layers::open_menu;
use super::components::{
    Anchor, Button, CardShadows, Mark, MenuItem, Scroll, Select, h_flex, heading_mark, page,
    setting_row, steady, v_flex,
};
use super::effects::set_motion;
use super::games::open_riot_form;
use super::icon::Icon;
use super::theme::{self, SYSTEM, Style, TextRamp as _, styles, theme};
use crate::app::Library;
use crate::domain::{Motion, Settings};

/// 使っている素材と、データの提供元。
const LICENSES: [(&str, &str, &str); 4] = [
    (
        "Fluent UI System Icons",
        "MIT",
        "https://github.com/microsoft/fluentui-system-icons",
    ),
    ("GPUI", "Apache-2.0", "https://www.gpui.rs"),
    ("AniList", "作品の情報", "https://anilist.co"),
    (
        "Riot Games API",
        "対戦の記録",
        "https://developer.riotgames.com",
    ),
];
/// 右に並ぶ部品の幅。揃えて、選んだものの長さで変わらないようにする。
const CONTROL_WIDTH: f32 = 220.;

pub struct SettingsPage {
    library: Entity<Library>,
    scroll: Scroll,
    shadows: CardShadows,
}

/// そのスタイルで選べる色。設定に保存する値と、名前と、見本。
fn colors(style: &'static Style) -> Vec<(&'static str, &'static str, Mark)> {
    let [light, dark] = [false, true].map(|dark| style.automatic(dark));
    let halves = linear_gradient(
        90.,
        linear_color_stop(light.page, 0.5),
        linear_color_stop(dark.page, 0.5),
    );
    let mark = Mark::Swatch {
        page: halves,
        accent: light.accent.into(),
    };
    let palettes = style.palettes.iter().map(|palette| {
        let mark = Mark::Swatch {
            page: palette.page.into(),
            accent: palette.accent.into(),
        };
        (palette.key.as_str(), palette.name.as_str(), mark)
    });
    let system = (SYSTEM, "Windowsに合わせる", mark);
    let system = style.follows_system().then_some(system);
    system.into_iter().chain(palettes).collect()
}

fn motion_icon(motion: Motion) -> Icon {
    match motion {
        Motion::System => Icon::Desktop,
        Motion::On => Icon::PlayCircle,
        Motion::Off => Icon::Prohibited,
    }
}

impl SettingsPage {
    pub fn new(library: Entity<Library>, cx: &mut Context<Self>) -> SettingsPage {
        // 取り込みの進み具合を見せる。
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        SettingsPage {
            library,
            scroll: Scroll::default(),
            shadows: CardShadows::default(),
        }
    }

    /// 設定を変えて、すぐに画面へ反映する。
    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        let settings = self.library.update(cx, |library, cx| {
            library.change_settings(cx, change);
            library.settings().clone()
        });
        theme::set_theme(&settings, cx);
        theme::apply_to_window(window, cx);
        set_motion(settings.motion, cx);
    }

    /// どれもドロップダウンで選ぶので、選択肢が増えてもこのカードの大きさは変わらない。
    fn render_look(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let current = theme(cx);
        let view = cx.entity();
        let style = Select::new(
            "theme-style",
            styles().iter().map(|style| style.name.as_str()),
            styles()
                .iter()
                .position(|style| std::ptr::eq(style, current.style))
                .unwrap_or_default(),
            move |ix, window, cx| {
                view.update(cx, |this, cx| {
                    this.change(window, cx, |settings| {
                        settings.style = styles()[ix].key.clone();
                    });
                });
            },
        );
        let choices = colors(current.style);
        let view = cx.entity();
        let color = Select::new(
            "theme-color",
            choices.iter().map(|&(_, name, _)| name),
            choices
                .iter()
                .position(|&(key, ..)| key == current.color)
                .unwrap_or_default(),
            {
                let keys: Vec<&str> = choices.iter().map(|&(key, ..)| key).collect();
                let style = current.style;
                move |ix, window, cx| {
                    view.update(cx, |this, cx| {
                        this.change(window, cx, |settings| {
                            settings.set_color(&style.key, keys[ix]);
                        });
                    });
                }
            },
        )
        .marks(choices.iter().map(|&(.., mark)| mark));
        let view = cx.entity();
        let selected = self.library.read(cx).settings().motion;
        let motion = Select::new(
            "motion",
            Motion::ALL.map(Motion::label),
            Motion::ALL
                .iter()
                .position(|&motion| motion == selected)
                .unwrap_or_default(),
            move |ix, window, cx| {
                view.update(cx, |this, cx| {
                    this.change(window, cx, |settings| settings.motion = Motion::ALL[ix]);
                });
            },
        )
        .marks(Motion::ALL.map(|motion| Mark::Icon(motion_icon(motion), current.text_secondary)));
        let row = |glyph, label: &'static str, control: Select| {
            setting_row(glyph, label, control.width(CONTROL_WIDTH), cx)
        };
        self.shadows
            .card(cx)
            .py_2()
            .child(row(Icon::PaintBrush, "スタイル", style))
            // 1つしかなければ、選ぶことがない。
            .children(
                current
                    .style
                    .follows_system()
                    .then(|| row(Icon::Color, "カラー", color)),
            )
            .child(row(Icon::Sparkle, "アニメーション", motion))
    }

    /// つないでいないときは入力へ、つないだ後は、取り込みや解除を選べるメニューへ。
    fn render_accounts(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let connected = library.riot_id().is_some();
        let label = library.riot_id().unwrap_or("つなぐ").to_owned();
        let progress = library.riot_progress();
        let count = progress.filter(|&(_, total)| total > 0);
        let count = count.map(|(done, total)| {
            steady(
                format!("{done} / {total}件"),
                format!("{total} / {total}件"),
            )
            .caption()
            .text_right()
            .text_color(theme(cx).text_secondary)
        });
        let anchor = Anchor::default();
        let marker = anchor.marker();
        let library = self.library.clone();
        let riot = Button::new("riot")
            .fill()
            .icon(match (progress, connected) {
                (Some(_), _) => Icon::ArrowSync,
                (None, true) => Icon::Person,
                (None, false) => Icon::Add,
            })
            .spinning(progress.is_some())
            .label(label)
            .on_click(move |_, window, cx| {
                if !connected {
                    return open_riot_form(library.clone(), window, cx);
                }
                let [import, change, leave] = [(); 3].map(|()| library.clone());
                let items = vec![
                    MenuItem::new("いま取り込む")
                        .icon(Icon::ArrowSync)
                        .on_click(move |_, cx| {
                            import.update(cx, |library, cx| library.import_from_riot(true, cx));
                        }),
                    MenuItem::new("Riot IDとキーを変更")
                        .icon(Icon::Key)
                        .on_click(move |window, cx| open_riot_form(change.clone(), window, cx)),
                    MenuItem::separator(),
                    MenuItem::new("解除")
                        .icon(Icon::Disconnect)
                        .destructive()
                        .on_click(move |_, cx| {
                            leave.update(cx, |library, cx| library.disconnect_riot(cx));
                        }),
                ];
                open_menu(anchor.bounds(), items, window, cx);
            });
        let control = div()
            .relative()
            .w(px(CONTROL_WIDTH))
            .child(marker)
            .child(riot);
        self.shadows.card(cx).py_2().child(setting_row(
            Icon::Trophy,
            "Riot Games",
            h_flex().gap_3().children(count).child(control),
            cx,
        ))
    }

    fn render_about(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let data_dir = self.library.read(cx).data_dir().to_owned();
        let data_path = data_dir.to_string_lossy().into_owned();
        let open_folder = Button::new("open-data-folder")
            .fill()
            .icon(Icon::FolderOpen)
            .label("フォルダーを開く")
            .tooltip(data_path)
            .on_click(move |_, _, cx| cx.open_with_system(&data_dir));
        let anchor = Anchor::default();
        let licenses = div().relative().child(anchor.marker()).child(
            Button::new("licenses")
                .fill()
                .icon(Icon::Certificate)
                .label("ライセンス")
                .on_click(move |_, window, cx| {
                    let items = LICENSES.map(|(name, license, url)| {
                        MenuItem::new(name)
                            .icon(Icon::Open)
                            .detail(license)
                            .on_click(move |_, cx| cx.open_url(url))
                    });
                    open_menu(anchor.bounds(), items.into(), window, cx);
                }),
        );
        let wide = || div().w(px(CONTROL_WIDTH));
        self.shadows
            .card(cx)
            .py_2()
            .child(setting_row(
                Icon::Database,
                "データ",
                wide().child(open_folder),
                cx,
            ))
            .child(setting_row(
                Icon::Info,
                concat!("Drawbridge ", env!("CARGO_PKG_VERSION")),
                wide().child(licenses),
                cx,
            ))
    }
}

/// 見出しと中身の左端を揃える。
fn column() -> Div {
    v_flex().w_full().max_w(px(640.))
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = h_flex().w_full().justify_center().child(
            column().child(
                h_flex()
                    .children(heading_mark(cx))
                    .font(theme(cx).display.clone())
                    .title()
                    .child("設定"),
            ),
        );
        let content = h_flex().justify_center().px(px(PAGE_MARGIN)).pb_8().child(
            column()
                .relative()
                .gap_4()
                .child(self.shadows.layer())
                .child(self.render_look(cx))
                .child(self.render_accounts(cx))
                .child(self.render_about(cx)),
        );
        page("settings", &self.scroll, header, content, window, cx)
    }
}
