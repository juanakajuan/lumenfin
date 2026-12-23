mod addon;
mod app;
mod calendar;
mod details_enrichment;
mod discord;
mod downloads;
mod engine;
mod http;
mod i18n;
mod media_id;
mod mpris;
mod player;
mod profiles;
mod release_notifications;
mod server;
mod skip_segments;
mod store;
mod sync;
mod ui;

pub use app::*;

use gpui::{prelude::*, *};
use std::{sync::Arc, thread};
use store::Data;

pub(crate) const ICON_SVG: &[u8] = include_bytes!("../assets/lumenfin.svg");
pub(crate) const ICON_PNG_256: &[u8] = include_bytes!("../assets/lumenfin-256.png");
pub(crate) const ICON_PNG_128: &[u8] = include_bytes!("../assets/lumenfin-128.png");

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    image::load_from_memory_with_format(ICON_PNG_128, image::ImageFormat::Png)
        .ok()
        .map(|img| Arc::new(img.to_rgba8()))
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--import-addon") {
        if let Err(e) = import_addon(std::env::args().nth(2).as_deref() == Some("--check")) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    let dev_launch = std::env::var_os("CARGO_MANIFEST_DIR").as_deref()
        == Some(std::ffi::OsStr::new(env!("CARGO_MANIFEST_DIR")));
    if !dev_launch {
        thread::spawn(install_desktop_integration);
    }
    let platform = gpui_platform::current_platform(false);
    gpui::Application::with_platform(platform.clone())
        .with_assets(ui::icons::IconAssets)
        .run(move |cx| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let loaded_data = Data::load();
            let initial_window = loaded_data
                .as_ref()
                .map(|d| d.window.sanitized())
                .unwrap_or_default();
            let rect = Bounds::centered(
                None,
                size(px(initial_window.width), px(initial_window.height)),
                cx,
            );
            let window_bounds = if initial_window.maximized {
                WindowBounds::Maximized(rect)
            } else {
                WindowBounds::Windowed(rect)
            };
            let window_platform = platform.clone();
            let mut loaded_data = Some(loaded_data);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(window_bounds),
                    app_id: Some(APP_ID.into()),
                    icon: load_window_icon(),
                    window_background: WindowBackgroundAppearance::Blurred,
                    inactive_frame_interval: None,
                    low_power_frame_interval: None,
                    thermal_frame_interval: None,
                    ..Default::default()
                },
                move |w, cx| {
                    w.set_window_title(if dev_launch {
                        "Lumenfin (Dev)"
                    } else {
                        "Lumenfin"
                    });
                    let data_result = loaded_data.take().unwrap_or_else(Data::load);
                    let entity = cx.new(|cx| {
                        Session::new(window_platform.clone(), dev_launch, data_result, w, cx)
                    });
                    let close_entity = entity.downgrade();
                    w.on_window_should_close(cx, move |w, cx| {
                        let _ = close_entity.update(cx, |s, _| {
                            s.shutdown_player();
                            s.shutdown_mpris();
                            s.shutdown_discord();
                            s.flush_window_state(w);
                            s.shutdown_engine();
                            let _ = s.flush_saves();
                        });
                        true
                    });
                    entity
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
