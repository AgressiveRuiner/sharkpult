//! Не Windows: только окно `--demo`.

use crate::settings::Settings;

pub fn autostart() -> bool {
    false
}

pub fn set_autostart(_: bool) -> Result<(), String> {
    Ok(())
}

pub fn hide_window(_: &eframe::egui::Context) {}

pub fn window_ready(_: &eframe::CreationContext<'_>) {}

pub fn run(_: &[String], _: Settings) -> eframe::Result {
    eprintln!("SharkPult работает в Windows. Здесь есть только --demo");
    Ok(())
}
