#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod check;
mod demo;
mod headset;
mod i18n;
mod mix;
mod paint;
mod protocol;
mod settings;
#[cfg(windows)]
#[path = "win/mod.rs"]
mod sys;
#[cfg(not(windows))]
#[path = "other.rs"]
mod sys;
mod ui;

use eframe::egui;

fn window(app: app::App, tray: bool, visible: bool, page: ui::Page) -> eframe::Result {
    let icon = egui::IconData { rgba: paint::icon(64, Some(100)), width: 64, height: 64 };
    let viewport = egui::ViewportBuilder::default()
        .with_title("SharkPult")
        .with_inner_size(if cfg!(windows) || !app.lock().panel { [980.0, 700.0] } else { [380.0, 620.0] })
        .with_min_inner_size(if cfg!(windows) || !app.lock().panel { [720.0, 480.0] } else { [380.0, 200.0] })
        .with_visible(visible)
        .with_icon(icon);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "SharkPult",
        options,
        Box::new(move |cc| {
            ui::style(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            app.on_change(move || ctx.request_repaint());
            sys::window_ready(cc, &app, visible);
            Ok(Box::new(ui::Window::new(app, tray, page)))
        }),
    )
}

/// Окно с ненастоящими наушниками: посмотреть программу без устройства.
fn demo(page: usize, panel: bool) -> eframe::Result {
    let (app, device, _audio) = app::App::new(settings::Settings::default());
    {
        let mut s = app.lock();
        let v = |level| Some(app::Volume { level, muted: false });
        s.audio =
            app::Audio { game: v(64), chat: v(80), mic: v(92), bluetooth: None, defaults_set: false, elsewhere: false };
        s.panel = panel;
        let app = |exe: &str, name: &str, level, muted| app::AppVolume {
            exe: exe.into(),
            name: name.into(),
            volume: app::Volume { level, muted },
        };
        s.apps = vec![
            app("chrome.exe", "Google Chrome", 30, false),
            app("discord.exe", "Discord", 80, false),
            app("cs2.exe", "Counter-Strike 2", 100, true),
            app("", "", 45, false),
        ];
        s.recent_apps = vec!["cs2.exe".into(), "discord.exe".into()];
    }
    let worker = app.clone();
    std::thread::spawn(move || app::device_loop(&worker, &device, || Some((demo::FakeHeadset::new(), true))));
    window(app, false, true, ui::Page::from_index(page))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let loaded = settings::load();
    i18n::set(loaded.language);
    let result = match args.first().map(String::as_str) {
        Some("--demo") => {
            demo(args.get(1).and_then(|n| n.parse().ok()).unwrap_or(0), args.get(1).is_some_and(|a| a == "panel"))
        }
        _ => sys::run(&args, loaded),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
