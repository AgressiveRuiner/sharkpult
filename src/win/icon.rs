//! Имя и значок программы из её файла.

use std::ffi::c_void;
use std::sync::Arc;

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{HSTRING, PCWSTR};

use crate::app::Picture;

pub struct Info {
    pub name: String,
    pub picture: Option<Picture>,
}

pub fn info(exe: &str, pid: u32) -> Info {
    let plain = exe.strip_suffix(".exe").unwrap_or(exe).to_string();
    if exe.is_empty() {
        return Info { name: plain, picture: None };
    }
    let Some(path) = super::exe_path(pid) else { return Info { name: plain, picture: None } };
    let path = HSTRING::from(path);
    Info { name: description(&path).unwrap_or(plain), picture: picture(&path) }
}

/// Описание из свойств файла: «Google Chrome», а не «chrome».
fn description(path: &HSTRING) -> Option<String> {
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| {
            let (mut at, mut len): (*mut c_void, u32) = (std::ptr::null_mut(), 0);
            let found = VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(key), &mut at, &mut len).as_bool();
            (found && !at.is_null() && len > 0).then_some((at.cast::<u16>(), len as usize))
        };
        let (at, len) = query("\\VarFileInfo\\Translation").filter(|t| t.1 >= 4)?;
        let _ = len;
        let (language, page) = (at.read_unaligned(), at.add(1).read_unaligned());
        let (text, len) = query(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_string())
    }
}

fn picture(path: &HSTRING) -> Option<Picture> {
    unsafe {
        let mut icon = HICON::default();
        SHDefExtractIconW(PCWSTR(path.as_ptr()), 0, 0, Some(&mut icon), None, 48).ok().ok()?;
        if icon.is_invalid() {
            return None;
        }
        let mut parts = ICONINFO::default();
        let known = GetIconInfo(icon, &mut parts).is_ok();
        let result = if known { pixels(&parts) } else { None };
        if known {
            let _ = DeleteObject(parts.hbmColor.into());
            let _ = DeleteObject(parts.hbmMask.into());
        }
        let _ = DestroyIcon(icon);
        result.map(Arc::new)
    }
}

unsafe fn pixels(parts: &ICONINFO) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut bitmap = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        if GetObjectW(parts.hbmColor.into(), size, Some((&raw mut bitmap).cast())) == 0 {
            return None;
        }
        let (w, h) = (bitmap.bmWidth, bitmap.bmHeight);
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
            return None;
        }
        let read = |source: HBITMAP| {
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let mut data = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let lines = GetDIBits(dc, source, 0, h as u32, Some(data.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            (lines == h).then_some(data)
        };
        let mut data = read(parts.hbmColor)?;
        let opaque = data.iter().skip(3).step_by(4).all(|a| *a == 0);
        // У старых значков прозрачность лежит в маске.
        let mask = if opaque { read(parts.hbmMask) } else { None };
        for (i, p) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p.swap(0, 2);
            if opaque {
                p[3] = if mask.as_ref().is_some_and(|m| m[i * 4] != 0) { 0 } else { 255 };
            }
        }
        Some((w as u32, h as u32, data))
    }
}
