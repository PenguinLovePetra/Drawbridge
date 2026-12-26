#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod data;
mod domain;
#[cfg(test)]
mod layers;
mod ui;

use gpui::{
    App, AppContext as _, Bounds, Pixels, Point, TaskExt as _, TitlebarOptions, WindowBounds,
    WindowOptions, point, px, size,
};

use crate::app::Library;
use crate::domain::Settings;
use crate::ui::{AppView, Assets, ErrorView};

fn main() {
    gpui_platform::application().with_assets(Assets).run(|cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let library = Library::open(cx);
        let settings = match &library {
            Ok(library) => library.read(cx).settings().clone(),
            Err(_) => Settings::default(),
        };
        ui::init(&settings, cx);

        let options = window_options(cx);
        match library {
            Ok(library) => cx
                .open_window(options, |window, cx| {
                    cx.new(|cx| AppView::new(library, window, cx))
                })
                .detach_and_log_err(cx),
            Err(error) => cx
                .open_window(options, move |window, cx| {
                    cx.new(|cx| ErrorView::new(&error, window, cx))
                })
                .detach_and_log_err(cx),
        }
        // 場所を指定して開くのは確認のときなので、作業中のウィンドウの前に出ない。
        if test_origin().is_none() {
            cx.activate(true);
        }
    });
}

fn window_options(cx: &App) -> WindowOptions {
    let size_of_window = size(px(1240.), px(820.));
    let origin = test_origin();
    WindowOptions {
        window_bounds: Some(match origin {
            Some(origin) => WindowBounds::Windowed(Bounds::new(origin, size_of_window)),
            None => WindowBounds::centered(None, size_of_window, cx),
        }),
        focus: origin.is_none(),
        display_id: origin.and_then(|origin| {
            let displays = cx.displays();
            let display = displays
                .iter()
                .find(|display| display.bounds().contains(&origin))?;
            Some(display.id())
        }),
        window_min_size: Some(size(px(720.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Drawbridge".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        ..Default::default()
    }
}

/// `DRAWBRIDGE_WINDOW` に「-2200,200」のように書くと、その場所に、前に出ずに開く。
fn test_origin() -> Option<Point<Pixels>> {
    let value = std::env::var("DRAWBRIDGE_WINDOW").ok()?;
    let (x, y) = value.split_once(',')?;
    Some(point(
        px(x.trim().parse().ok()?),
        px(y.trim().parse().ok()?),
    ))
}
