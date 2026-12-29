//! Настройки программы. Настройки самих наушников хранят наушники.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::headset::BALANCE_CENTER;
use crate::i18n;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub exe: String,
    pub slot: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: i18n::Setting,
    /// Плашка на экране при повороте колеса и нажатии кнопок.
    pub osd: bool,
    pub hotkeys: bool,
    /// Значок в трее. Без него окошко открывают с панели WinRust.
    pub tray: bool,
    /// Переводить звук Windows на донгл или Bluetooth вслед за наушниками.
    pub follow: bool,
    /// Эквалайзер для игр: пока окно впереди, включена его ячейка.
    pub rules: Vec<Rule>,
    /// По Bluetooth баланс делает программа, это её положение 0..=20.
    pub soft_balance: u8,
    /// Что считать чатом при балансе по Bluetooth.
    pub chat_apps: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let chat = [
            "discord.exe",
            "telegram.exe",
            "ms-teams.exe",
            "skype.exe",
            "ts3client_win64.exe",
            "zoom.exe",
            "viber.exe",
            "whatsapp.exe",
        ];
        Self {
            language: i18n::Setting::Auto,
            osd: true,
            hotkeys: true,
            tray: true,
            follow: true,
            rules: Vec::new(),
            soft_balance: BALANCE_CENTER,
            chat_apps: chat.map(String::from).to_vec(),
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("SHARKPULT_HOME").map(PathBuf::from);
    base.unwrap_or_else(|| {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("SharkPult")
    })
}

pub fn load() -> Settings {
    let path = dir().join("settings.json");
    let Ok(text) = std::fs::read(&path) else { return Settings::default() };
    serde_json::from_slice(&text).unwrap_or_else(|_| {
        // Битый файл не затираем молча: человек мог править его руками.
        let _ = std::fs::rename(&path, path.with_extension("json.bad"));
        Settings::default()
    })
}

pub fn save(settings: &Settings) -> Result<(), String> {
    write("settings.json", &serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?)
}

/// Через временный файл, чтобы сбой питания не оставил половину.
pub fn write(name: &str, data: &[u8]) -> Result<(), String> {
    let path = dir().join(name);
    let temp = path.with_extension("tmp");
    std::fs::create_dir_all(dir()).and_then(|()| std::fs::write(&temp, data)).map_err(|e| e.to_string())?;
    std::fs::rename(temp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_get_defaults() {
        let s: Settings = serde_json::from_str(r#"{"osd":false,"language":"ro"}"#).unwrap();
        assert!(!s.osd && s.hotkeys && !s.chat_apps.is_empty());
        assert_eq!(s.language, i18n::Setting::Ro);
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);
    }
}
