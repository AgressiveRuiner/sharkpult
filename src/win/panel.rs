//! Одно окно в двух видах: обычное и маленькое без рамки у значка, как окошки Windows.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

use super::find_window;
use crate::app::App;

const WIDTH: f32 = 380.0;
const GAP: f32 = 10.0;

struct Full {
    style: isize,
    ex: isize,
    place: WINDOWPLACEMENT,
}

struct State {
    full: Option<Full>,
    /// Где щёлкнули.
    at: POINT,
    height: f32,
    shown: Option<Instant>,
    hidden: Option<Instant>,
    /// Окно получило фокус: теперь его потеря закрывает окошко.
    focused: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    full: None,
    at: POINT { x: 0, y: 0 },
    height: 560.0,
    shown: None,
    hidden: None,
    focused: false,
});
static OPEN: AtomicBool = AtomicBool::new(false);

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Рядом с точкой щелчка, но целиком в рабочей области.
fn origin(at: POINT, w: i32, h: i32, gap: i32, work: RECT) -> (i32, i32) {
    let x = (at.x - w / 2).min(work.right - w - gap).max(work.left + gap);
    let low = at.y > (work.top + work.bottom) / 2;
    let y = if low { work.bottom - h - gap } else { work.top + gap };
    (x, y.max(work.top + gap))
}

fn place(hwnd: HWND, at: POINT, height: f32) {
    unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let k = dx as f32 / 96.0;
        let (w, gap) = ((WIDTH * k).round() as i32, (GAP * k) as i32);
        let h = ((height * k).ceil() as i32).min(info.rcWork.bottom - info.rcWork.top - 2 * gap);
        let (x, y) = origin(at, w, h, gap, info.rcWork);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

fn corners(hwnd: HWND, round: bool) {
    let value = if round { DWMWCP_ROUND } else { DWMWCP_DEFAULT };
    let size = size_of_val(&value) as u32;
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const value).cast(), size) };
}

/// Окно есть, но на экране его не видно.
pub fn cloak(on: bool) {
    let value = BOOL::from(on);
    if let Some(hwnd) = find_window() {
        let _ =
            unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const value).cast(), size_of::<BOOL>() as u32) };
    }
}

/// Щелчок по значку: открыть у него или закрыть.
pub fn toggle(app: &App, at: POINT) {
    let Some(hwnd) = find_window() else { return };
    if OPEN.load(Relaxed) {
        hide();
        return;
    }
    // Этот же щелчок только что забрал фокус и закрыл окошко.
    if state().hidden.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) {
        return;
    }
    app.lock().panel = true;
    let height = {
        let mut s = state();
        s.at = at;
        s.shown = Some(Instant::now());
        s.focused = false;
        s.height
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let mut place_now = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = GetWindowPlacement(hwnd, &mut place_now);
        let (style, ex) = (GetWindowLongPtrW(hwnd, GWL_STYLE), GetWindowLongPtrW(hwnd, GWL_EXSTYLE));
        state().full.get_or_insert(Full { style, ex, place: place_now });
        let frame = (WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE | WS_MINIMIZE).0 as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame | WS_POPUP.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_APPWINDOW.0 as isize) | WS_EX_TOOLWINDOW.0 as isize);
        corners(hwnd, true);
        place(hwnd, at, height);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    OPEN.store(true, Relaxed);
    app.changed();
}

pub fn hide() {
    if let Some(hwnd) = find_window() {
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
    if OPEN.swap(false, Relaxed) {
        state().hidden = Some(Instant::now());
    }
}

/// Обычное окно с прежним местом и рамкой.
pub fn open_full(app: &App) {
    let Some(hwnd) = find_window() else { return };
    app.lock().panel = false;
    OPEN.store(false, Relaxed);
    let full = state().full.take();
    unsafe {
        if let Some(f) = full {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let hidden = !(WS_VISIBLE | WS_MINIMIZE | WS_MAXIMIZE).0 as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, f.style & hidden);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, f.ex);
            corners(hwnd, false);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
            let mut place = f.place;
            place.showCmd =
                if place.showCmd == SW_SHOWMAXIMIZED.0 as u32 { place.showCmd } else { SW_SHOWNORMAL.0 as u32 };
            let _ = SetWindowPlacement(hwnd, &place);
        }
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
    app.changed();
}

/// Подгоняет высоту под содержимое.
pub fn fit(height: f32) {
    if !OPEN.load(Relaxed) {
        return;
    }
    let at = {
        let mut s = state();
        if (s.height - height).abs() < 1.0 {
            return;
        }
        s.height = height;
        s.at
    };
    if let Some(hwnd) = find_window() {
        place(hwnd, at, height);
    }
}

/// Закрывает окошко, когда ушли в другое окно или щёлкнули мимо. Зовут несколько раз в секунду.
pub fn tick(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        return;
    }
    let away = unsafe {
        let front = GetForegroundWindow() == hwnd;
        let mut s = state();
        if s.shown.is_none_or(|t| t.elapsed() < Duration::from_millis(300)) {
            s.focused |= front;
            return;
        }
        let lost = s.focused && !front;
        s.focused |= front;
        let pressed = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        let (mut r, mut p) = (RECT::default(), POINT::default());
        let known = GetWindowRect(hwnd, &mut r).is_ok() && GetCursorPos(&mut p).is_ok();
        // Ползунок можно вести и за край окна, поэтому щелчок мимо важен, только если фокуса нет.
        lost || (known && pressed && !front && !PtInRect(&r, p).as_bool())
    };
    if away {
        hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_stays_inside_the_work_area() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let at = |x, y| origin(POINT { x, y }, 380, 600, 10, work);
        assert_eq!(at(1000, 1060), (810, 430));
        assert_eq!(at(1900, 1060), (1530, 430));
        assert_eq!(at(5, 10), (10, 10));
        let left = RECT { left: -1280, top: 40, right: 0, bottom: 760 };
        assert_eq!(origin(POINT { x: -10, y: 20 }, 380, 600, 10, left), (-390, 50));
    }
}
