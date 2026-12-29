//! Не Windows: только окно `--demo`.

use crate::settings::Settings;

pub fn autostart() -> bool {
    false
}

pub fn set_autostart(_: bool) -> Result<(), String> {
    Ok(())
}

pub fn hide_window(_: &eframe::egui::Context) {}

pub fn fit_panel(_: &eframe::egui::Context, _: f32) {}

pub fn open_full(app: &crate::app::App) {
    app.lock().panel = false;
}

pub fn quit() {
    std::process::exit(0);
}

pub fn window_ready(_: &eframe::CreationContext<'_>, _: &crate::app::App, _: bool) {}

pub fn run(_: &[String], _: Settings) -> eframe::Result {
    eprintln!("SharkPult работает в Windows. Здесь есть только --demo");
    Ok(())
}
