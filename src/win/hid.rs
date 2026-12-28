//! Канал HID до донгла или кабеля.

use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Threading::*;
use windows::core::PCWSTR;

use crate::headset::Link;
use crate::protocol::{LEN, Report};

const VENDOR: u16 = 0x1532;
const CABLE: u16 = 0x0576;
const DONGLE: u16 = 0x0577;

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Одно чтение всегда висит в ожидании: так события колеса не теряются между опросами.
struct Pending {
    overlapped: OVERLAPPED,
    buffer: Report,
}

pub struct Hid {
    file: Owned,
    read_event: Owned,
    write_event: Owned,
    pending: Box<Pending>,
    reading: bool,
}

fn event() -> Option<Owned> {
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok().map(Owned)
}

impl Hid {
    fn start_read(&mut self) -> Result<(), String> {
        unsafe {
            let _ = ResetEvent(self.read_event.0);
            self.pending.overlapped = OVERLAPPED { hEvent: self.read_event.0, ..Default::default() };
            let overlapped = &raw mut self.pending.overlapped;
            match ReadFile(self.file.0, Some(&mut self.pending.buffer), None, Some(overlapped)) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(e) => return Err(e.message()),
            }
        }
        self.reading = true;
        Ok(())
    }
}

impl Link for Hid {
    fn send(&mut self, report: &Report) -> Result<(), String> {
        unsafe {
            let _ = ResetEvent(self.write_event.0);
            let mut overlapped = OVERLAPPED { hEvent: self.write_event.0, ..Default::default() };
            match WriteFile(self.file.0, Some(report), None, Some(&mut overlapped)) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(e) => return Err(e.message()),
            }
            if WaitForSingleObject(self.write_event.0, 1000) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.file.0, Some(&overlapped));
            }
            // Ждём и отменённую запись: `overlapped` живёт на стеке.
            let mut written = 0;
            GetOverlappedResult(self.file.0, &overlapped, &mut written, true).map_err(|e| e.message())
        }
    }

    fn recv(&mut self, wait: Duration) -> Result<Option<Report>, String> {
        if !self.reading {
            self.start_read()?;
        }
        unsafe {
            if WaitForSingleObject(self.read_event.0, wait.as_millis() as u32) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            self.reading = false;
            let mut read = 0;
            GetOverlappedResult(self.file.0, &self.pending.overlapped, &mut read, true).map_err(|e| e.message())?;
            Ok((read as usize == LEN).then_some(self.pending.buffer))
        }
    }
}

impl Drop for Hid {
    fn drop(&mut self) {
        if self.reading {
            unsafe {
                let _ = CancelIoEx(self.file.0, Some(&self.pending.overlapped));
                let mut read = 0;
                let _ = GetOverlappedResult(self.file.0, &self.pending.overlapped, &mut read, true);
            }
        }
    }
}

fn paths() -> Vec<Vec<u16>> {
    let mut out = Vec::new();
    unsafe {
        let guid = HidD_GetHidGuid();
        let flags = DIGCF_PRESENT | DIGCF_DEVICEINTERFACE;
        let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, flags) else { return out };
        for index in 0.. {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, index, &mut interface).is_err() {
                break;
            }
            let mut size = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &interface, None, 0, Some(&mut size), None);
            if size == 0 {
                continue;
            }
            // u64 ради выравнивания структуры переменной длины.
            let mut storage = vec![0u64; (size as usize).div_ceil(8)];
            let detail = storage.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &interface, Some(detail), size, None, None).is_ok() {
                let path = PCWSTR((&raw const (*detail).DevicePath).cast());
                let mut wide = path.as_wide().to_vec();
                wide.push(0);
                out.push(wide);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

fn create(path: &[u16], access: u32) -> Option<Owned> {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let path = PCWSTR(path.as_ptr());
    unsafe { CreateFileW(path, access, share, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None) }.ok().map(Owned)
}

/// Идентификатор товара, если это управляющая коллекция наушников.
fn control(path: &[u16]) -> Option<u16> {
    let file = create(path, 0)?;
    unsafe {
        let mut attributes = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
        if HidD_GetAttributes(file.0, &mut attributes) == 0
            || attributes.VendorID != VENDOR
            || !matches!(attributes.ProductID, CABLE | DONGLE)
        {
            return None;
        }
        let mut data = PHIDP_PREPARSED_DATA::default();
        if HidD_GetPreparsedData(file.0, &mut data) == 0 {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let ok = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        let _ = HidD_FreePreparsedData(data);
        let sizes = (caps.InputReportByteLength as usize, caps.OutputReportByteLength as usize);
        (ok && caps.UsagePage == 0xFF14 && caps.Usage == 1 && sizes == (LEN, LEN)).then_some(attributes.ProductID)
    }
}

/// Кабель главнее донгла: с ним радио выключено.
pub fn open() -> Option<(Hid, bool)> {
    let mut found: Vec<_> = paths().into_iter().filter_map(|p| control(&p).map(|id| (id != CABLE, p))).collect();
    found.sort();
    for (wireless, path) in found {
        let Some(file) = create(&path, (GENERIC_READ | GENERIC_WRITE).0) else { continue };
        let (Some(read_event), Some(write_event)) = (event(), event()) else { continue };
        let pending = Box::new(Pending { overlapped: OVERLAPPED::default(), buffer: [0; LEN] });
        let mut hid = Hid { file, read_event, write_event, pending, reading: false };
        if hid.start_read().is_ok() {
            return Some((hid, wireless));
        }
    }
    None
}
