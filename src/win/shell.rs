//! Трей, горячие клавиши, плашка на экране и эквалайзер для игр. Всё в одном потоке с циклом сообщений.

use std::time::{Duration, Instant};

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForMonitor;
use windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::app::{App, Connection, Notice, anc_name};
use crate::headset::{Anc, AncMode, Change};
use crate::i18n::tr;
use crate::paint;

pub const CLASS: PCWSTR = w!("SharkPultOsd");
const WAKE: u32 = WM_APP + 1;
pub const OPEN: u32 = WM_APP + 2;
pub const QUIT: u32 = WM_APP + 3;
/// Панель WinRust показывает заряд отсюда: процент + 1, ноль значит «неизвестно».
const BATTERY: PCWSTR = w!("SharkPultBattery");
const SHOWN: Duration = Duration::from_millis(1700);

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

struct Osd {
    hwnd: HWND,
    until: Option<Instant>,
}

impl Osd {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(style, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)?;
            Ok(Self { hwnd, until: None })
        }
    }

    /// На экране с активным окном, над панелью задач.
    fn show(&mut self, notice: &Notice) {
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let k = dx as f32 / 96.0;
            let (width, height, mut pixels) = paint::osd(notice, k);
            // GDI ждёт BGRA.
            for p in pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            let (w, h) = (width as i32, height as i32);
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let bitmap_info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let dc = CreateCompatibleDC(None);
            if let Ok(bitmap) = CreateDIBSection(Some(dc), &bitmap_info, DIB_RGB_COLORS, &mut bits, None, 0) {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
                let old = SelectObject(dc, bitmap.into());
                let area = info.rcWork;
                let at = POINT { x: (area.left + area.right - w) / 2, y: area.bottom - h - (56.0 * k) as i32 };
                let size = SIZE { cx: w, cy: h };
                let from = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                };
                let _ = UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&at),
                    Some(&size),
                    Some(dc),
                    Some(&from),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.until = Some(Instant::now() + SHOWN);
                SetTimer(Some(self.hwnd), 2, SHOWN.as_millis() as u32 + 20, None);
            }
            let _ = DeleteDC(dc);
        }
    }

    fn tick(&mut self) {
        if self.until.is_some_and(|t| Instant::now() >= t) {
            self.until = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), 2);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

const KEYS: [(i32, VIRTUAL_KEY); 5] = [(1, VK_PRIOR), (2, VK_NEXT), (3, VK_HOME), (4, VK_N), (5, VK_M)];

fn hotkeys(on: bool) -> Vec<i32> {
    let mut busy = Vec::new();
    for (id, key) in KEYS {
        unsafe {
            let _ = UnregisterHotKey(None, id);
            // Держать клавишу нужно только для баланса.
            let repeat = if id <= 2 { HOT_KEY_MODIFIERS(0) } else { MOD_NOREPEAT };
            if on && RegisterHotKey(None, id, MOD_CONTROL | MOD_ALT | repeat, key.0 as u32).is_err() {
                busy.push(id);
            }
        }
    }
    busy
}

struct Tray {
    icon: TrayIcon,
    modes: [CheckMenuItem; 3],
    open: MenuItem,
    center: MenuItem,
    mic: MenuItem,
    quit: MenuItem,
    shown: (Option<u8>, String),
}

impl Tray {
    fn new() -> Option<Self> {
        let item = |t: &str| MenuItem::new(t, true, None);
        let open = item(tr("Открыть", "Open", "Deschide"));
        let center = item(tr("Игра и чат поровну", "Game and chat even", "Joc și chat egal"));
        let mic = item(tr(
            "Микрофон: выключить или включить",
            "Microphone: mute or unmute",
            "Microfon: oprește sau pornește",
        ));
        let quit = item(tr("Выход", "Quit", "Ieșire"));
        let modes = [AncMode::Off, AncMode::On, AncMode::Ambient].map(|m| {
            let name = match m {
                AncMode::Off => tr("Шумоподавление выключено", "Noise cancelling off", "Anulare zgomot oprită"),
                _ => anc_name(m),
            };
            CheckMenuItem::new(name, true, false, None)
        });
        let menu = Menu::new();
        menu.append(&open).ok()?;
        menu.append(&PredefinedMenuItem::separator()).ok()?;
        for m in &modes {
            menu.append(m).ok()?;
        }
        menu.append(&PredefinedMenuItem::separator()).ok()?;
        menu.append(&center).ok()?;
        menu.append(&mic).ok()?;
        menu.append(&PredefinedMenuItem::separator()).ok()?;
        menu.append(&quit).ok()?;
        let image = Icon::from_rgba(paint::icon(32, None), 32, 32).ok()?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(image)
            .with_tooltip("SharkPult")
            .build()
            .ok()?;
        Some(Self { icon, modes, open, center, mic, quit, shown: (None, String::new()) })
    }

    fn update(&mut self, app: &App) {
        let (connection, battery, anc) = {
            let s = app.lock();
            (s.connection(), s.battery(), s.headset.anc)
        };
        for (item, mode) in self.modes.iter().zip([AncMode::Off, AncMode::On, AncMode::Ambient]) {
            item.set_checked(anc.is_some_and(|a| a.mode == mode));
            item.set_enabled(anc.is_some());
        }
        let link = match connection {
            Connection::None => tr("не подключены", "not connected", "neconectate"),
            Connection::Off => tr("выключены", "off", "oprite"),
            Connection::Radio => tr("2,4 ГГц", "2.4 GHz", "2,4 GHz"),
            Connection::Cable => tr("кабель", "cable", "cablu"),
            Connection::Bluetooth => "Bluetooth",
        };
        let charge = battery.map(|b| format!(", {b}%")).unwrap_or_default();
        let shown = (battery, format!("BlackShark V3 Pro: {link}{charge}"));
        if shown != self.shown {
            let _ = self.icon.set_tooltip(Some(&shown.1));
            if let Ok(image) = Icon::from_rgba(paint::icon(32, battery), 32, 32) {
                let _ = self.icon.set_icon(Some(image));
            }
            self.shown = shown;
        }
    }
}

/// Включает ячейку игры, пока её окно впереди, и возвращает прежнюю.
#[derive(Default)]
struct GameRules {
    front: String,
    before: Option<u8>,
}

impl GameRules {
    fn tick(&mut self, app: &App) {
        let Some(exe) = super::front_app() else { return };
        // Наше окно и проводник не считаются уходом из игры.
        if exe == self.front || matches!(exe.as_str(), "sharkpult.exe" | "explorer.exe" | "topbar.exe") {
            return;
        }
        self.front = exe.clone();
        let (wanted, active) = {
            let mut s = app.lock();
            s.recent_apps.retain(|e| *e != exe);
            s.recent_apps.insert(0, exe.clone());
            s.recent_apps.truncate(15);
            let rule = s.settings.rules.iter().find(|r| r.exe.eq_ignore_ascii_case(&exe)).map(|r| r.slot);
            (rule, s.headset.active_slot().map(|x| x.index))
        };
        let Some(active) = active else { return };
        match wanted {
            Some(slot) => {
                self.before.get_or_insert(active);
                if slot != active {
                    app.change(Change::SelectSlot(slot));
                }
            }
            None => {
                if let Some(slot) = self.before.take()
                    && slot != active
                {
                    app.change(Change::SelectSlot(slot));
                }
            }
        }
    }
}

pub fn run(app: &App, quit: impl Fn()) {
    let Ok(mut osd) = Osd::new() else { return };
    let panel = unsafe { RegisterWindowMessageW(w!("SharkPultPanel")) };
    let mut tray_on = app.lock().settings.tray;
    let mut tray = if tray_on { Tray::new() } else { None };
    let mut language = app.lock().settings.language;
    let mut keys_on = app.lock().settings.hotkeys;
    let busy = hotkeys(keys_on);
    if !busy.is_empty() {
        app.fail(
            tr(
                "Часть горячих клавиш занята другой программой",
                "Some hotkeys are taken by another program",
                "Unele taste sunt ocupate de alt program",
            )
            .into(),
        );
    }
    let window = osd.hwnd.0 as usize;
    app.on_notice(move || {
        let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), WAKE, WPARAM(0), LPARAM(0)) };
    });
    unsafe { SetTimer(Some(osd.hwnd), 1, 1500, None) };
    let mut rules = GameRules::default();
    if let Some(t) = &mut tray {
        t.update(app);
    }
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_HOTKEY => match message.wParam.0 {
                1 => app.step_balance(-1),
                2 => app.step_balance(1),
                3 => app.step_balance(0),
                4 => app.cycle_anc(),
                5 => app.toggle_mic(),
                _ => {}
            },
            WAKE => {
                let (notice, settings, battery) = {
                    let mut s = app.lock();
                    (s.notices.pop(), (s.settings.language, s.settings.hotkeys, s.settings.tray), s.battery())
                };
                if let Some(n) = notice {
                    osd.show(&n);
                }
                let value = HANDLE(battery.map_or(0, |b| b as usize + 1) as *mut _);
                let _ = unsafe { SetPropW(osd.hwnd, BATTERY, Some(value)) };
                if (settings.0, settings.2) != (language, tray_on) {
                    (language, tray_on) = (settings.0, settings.2);
                    drop(tray.take());
                    tray = if tray_on { Tray::new() } else { None };
                }
                if settings.1 != keys_on {
                    keys_on = settings.1;
                    hotkeys(keys_on);
                }
                if let Some(t) = &mut tray {
                    t.update(app);
                }
            }
            OPEN => super::panel::open_full(app),
            QUIT => {
                drop(tray.take());
                hotkeys(false);
                quit();
                return;
            }
            // Щелчок по индикатору на панели WinRust.
            m if m == panel => {
                super::panel::toggle(app, POINT { x: message.wParam.0 as i32, y: message.lParam.0 as i32 });
            }
            WM_TIMER if message.wParam.0 == 1 => rules.tick(app),
            _ => {}
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        osd.tick();
        while let Ok(e) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = e
            {
                super::panel::toggle(app, POINT { x: position.x as i32, y: position.y as i32 });
            }
        }
        while let Ok(e) = MenuEvent::receiver().try_recv() {
            let Some(t) = &tray else { continue };
            if e.id == t.open.id() {
                super::panel::open_full(app);
            } else if e.id == t.center.id() {
                app.step_balance(0);
            } else if e.id == t.mic.id() {
                app.toggle_mic();
            } else if e.id == t.quit.id() {
                drop(tray.take());
                hotkeys(false);
                quit();
                return;
            } else if let Some(i) = t.modes.iter().position(|m| e.id == m.id()) {
                let anc = app.lock().headset.anc;
                if let Some(a) = anc {
                    app.change(Change::Anc(Anc { mode: [AncMode::Off, AncMode::On, AncMode::Ambient][i], ..a }));
                }
                t.modes.iter().enumerate().for_each(|(n, m)| m.set_checked(n == i));
            }
        }
    }
}
