//! Язык интерфейса: русский, английский или румынский.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Setting {
    /// Как в Windows.
    #[default]
    Auto,
    Ru,
    En,
    Ro,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(setting: Setting) {
    let index = match setting {
        Setting::Auto => system(),
        Setting::Ru => 0,
        Setting::En => 1,
        Setting::Ro => 2,
    };
    CURRENT.store(index, Ordering::Relaxed);
}

pub fn tr<T>(ru: T, en: T, ro: T) -> T {
    match CURRENT.load(Ordering::Relaxed) {
        0 => ru,
        1 => en,
        _ => ro,
    }
}

#[cfg(windows)]
fn system() -> u8 {
    // Младшие 10 бит — язык.
    match unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF {
        0x19 => 0,
        0x18 => 2,
        _ => 1,
    }
}

#[cfg(not(windows))]
fn system() -> u8 {
    0
}
