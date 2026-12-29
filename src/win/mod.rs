//! Windows: запуск, автозапуск, окно и мелкие запросы к системе.

mod audio;
mod hid;
mod icon;
mod panel;
mod shell;

use std::os::windows::ffi::OsStrExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PWSTR, w};

use crate::app::{self, App};
use crate::headset::Headset;
use crate::i18n::tr;
use crate::settings::Settings;
use crate::ui::Page;

const RUN_KEY: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: windows::core::PCWSTR = w!("SharkPult");

pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let result = unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut line: Vec<u16> = vec![b'"' as u16];
            line.extend(exe.as_os_str().encode_wide());
            line.extend("\" --tray\0".encode_utf16());
            let bytes = (line.len() * 2) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, NAME, REG_SZ.0, Some(line.as_ptr().cast()), bytes)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, NAME)
        }
    };
    match result {
        ERROR_SUCCESS => Ok(()),
        ERROR_FILE_NOT_FOUND if !on => Ok(()),
        e => Err(format!(
            "{}: {}",
            tr("Автозапуск не изменился", "Autostart did not change", "Pornirea automată nu s-a schimbat"),
            e.to_hresult().message()
        )),
    }
}

/// Имя файла процесса строчными буквами.
fn exe_name(pid: u32) -> Option<String> {
    Some(exe_path(pid)?.rsplit('\\').next()?.to_lowercase())
}

fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size);
        let _ = CloseHandle(process);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buffer[..size as usize]))
    }
}

fn front_app() -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    exe_name(pid)
}

fn synapse_running() -> bool {
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more && !found {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
            found = matches!(name.as_str(), "razerappengine.exe" | "razer synapse 3.exe");
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
        found
    }
}

/// Заряд, который наушники сообщают Windows по профилю Hands-Free.
fn bluetooth_battery() -> Option<u8> {
    const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
    const NAME: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac), pid: 10 };
    unsafe {
        let set = SetupDiGetClassDevsW(None, w!("BTHENUM"), None, DIGCF_PRESENT | DIGCF_ALLCLASSES).ok()?;
        let mut result = None;
        for index in 0.. {
            let mut device = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, index, &mut device).is_err() {
                break;
            }
            let (mut kind, mut size) = (Default::default(), 0);
            let mut name = [0u8; 512];
            if SetupDiGetDevicePropertyW(set, &device, &NAME, &mut kind, Some(&mut name), Some(&mut size), 0).is_err() {
                continue;
            }
            let wide: Vec<u16> =
                name[..size as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            if !String::from_utf16_lossy(&wide).to_lowercase().contains("blackshark v3 pro") {
                continue;
            }
            let mut value = [0u8; 1];
            if SetupDiGetDevicePropertyW(set, &device, &BATTERY, &mut kind, Some(&mut value), None, 0).is_ok()
                && value[0] <= 100
            {
                result = Some(value[0]);
                break;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        result
    }
}

fn find_window() -> Option<HWND> {
    // Класс winit: иначе под то же имя попадёт папка в проводнике.
    unsafe { FindWindowW(w!("Window Class"), w!("SharkPult")) }.ok()
}

pub fn hide_window(_: &eframe::egui::Context) {
    panel::hide();
}

pub fn fit_panel(_: &eframe::egui::Context, height: f32) {
    panel::fit(height);
}

pub use panel::open_full;

/// Выход из окна идёт через поток трея: он возвращает приложениям громкость.
pub fn quit() {
    if let Ok(shell) = unsafe { FindWindowW(shell::CLASS, None) } {
        let _ = unsafe { PostMessageW(Some(shell), shell::QUIT, WPARAM(0), LPARAM(0)) };
    }
}

pub fn window_ready(cc: &eframe::CreationContext<'_>, app: &App, show: bool) {
    // eframe показывает окно после первого кадра в любом случае. Для запуска в трее прячем его раньше, чем оно мелькнёт.
    if !show {
        panel::cloak(true);
    }
    // Показанное снаружи окно нужно перерисовать.
    let (ctx, app) = (cc.egui_ctx.clone(), app.clone());
    std::thread::spawn(move || {
        let (mut visible, mut starting) = (false, !show);
        loop {
            std::thread::sleep(Duration::from_millis(60));
            let hwnd = find_window();
            let now = hwnd.is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() });
            if starting && now {
                starting = false;
                panel::hide();
                panel::cloak(false);
                continue;
            }
            app.watch(now);
            if let Some(h) = hwnd.filter(|_| now) {
                panel::tick(h);
            }
            if now && !visible {
                ctx.request_repaint();
            }
            visible = now;
        }
    });
}

/// Проверка без окна: `--status файл` только читает, `--selftest файл` меняет и возвращает настройки.
fn report(path: &str, write: bool) {
    let value = match hid::open() {
        Some((link, wireless)) => {
            let mut headset = Headset::new(link, wireless);
            let probe: std::collections::BTreeMap<_, _> = headset.probe().into_iter().collect();
            let mut value = crate::check::run(&mut headset, write);
            value["probe"] = serde_json::json!(probe);
            value["wireless"] = wireless.into();
            value["synapse"] = synapse_running().into();
            value
        }
        None => serde_json::json!({ "error": "наушники не найдены", "bluetooth_battery": bluetooth_battery() }),
    };
    let text = serde_json::to_string_pretty(&value).unwrap_or_default();
    if let Err(e) = std::fs::write(path, text) {
        eprintln!("{path}: {e}");
    }
}

/// Записывает события колеса и кнопок: `--listen файл секунды`.
fn listen(path: &str, seconds: u64) {
    let mut lines = Vec::new();
    if let Some((link, wireless)) = hid::open() {
        let mut h = Headset::new(link, wireless);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            match h.poll(Duration::from_millis(100)) {
                Ok(events) => {
                    lines.extend(events.iter().map(|e| format!("{:.2} {e:?}", start.elapsed().as_secs_f32())))
                }
                Err(e) => {
                    lines.push(format!("{e:?}"));
                    break;
                }
            }
        }
    }
    let _ = std::fs::write(path, lines.join("\n"));
}

pub fn run(args: &[String], settings: Settings) -> eframe::Result {
    match args {
        [flag, path] if flag == "--status" || flag == "--selftest" => {
            report(path, flag == "--selftest");
            return Ok(());
        }
        [flag, path, seconds] if flag == "--listen" => {
            listen(path, seconds.parse().unwrap_or(20));
            return Ok(());
        }
        _ => {}
    }
    unsafe {
        // Описатель живёт до конца процесса.
        let _mutex = CreateMutexW(None, false, &HSTRING::from("Local\\SharkPult"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Первая копия открывает обычное окно.
            if let Ok(shell) = FindWindowW(shell::CLASS, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(shell, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(shell), shell::OPEN, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
    }
    let (app, device, audio_commands) = App::new(settings);
    let stop = Arc::new(AtomicBool::new(false));

    let worker = app.clone();
    std::thread::spawn(move || app::device_loop(&worker, &device, hid::open));

    let (worker, stopped) = (app.clone(), stop.clone());
    let audio = std::thread::spawn(move || audio::run(&worker, &audio_commands, &stopped));

    let worker = app.clone();
    std::thread::spawn(move || {
        let audio = std::cell::Cell::new(Some(audio));
        shell::run(&worker, || {
            // Сначала вернуть приложениям громкость, потом выходить.
            stop.store(true, Ordering::Relaxed);
            if let Some(a) = audio.take() {
                let _ = a.join();
            }
            std::process::exit(0);
        });
    });

    let visible = !args.iter().any(|a| a == "--tray");
    crate::window(app, true, visible, Page::Sound)
}
