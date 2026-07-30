use std::io;

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

use crate::{resolve_window, NativeRect};

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub bounds: NativeRect,
    pub work_area: NativeRect,
    pub dpi: u32,
    pub topology_generation: String,
}

pub fn enumerate_displays() -> io::Result<Vec<DisplayInfo>> {
    let mut handles = Vec::<isize>::new();
    unsafe {
        EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_monitor),
            LPARAM(std::ptr::from_mut(&mut handles) as isize),
        )
        .ok()
        .map_err(windows_error)?;
    }
    let mut displays = handles
        .into_iter()
        .map(display_info)
        .collect::<io::Result<Vec<_>>>()?;
    displays.sort_by(|left, right| left.id.cmp(&right.id));
    let generation = topology_generation(&displays);
    for display in &mut displays {
        display.topology_generation.clone_from(&generation);
    }
    Ok(displays)
}

pub fn resolve_display(id: &str) -> io::Result<DisplayInfo> {
    enumerate_displays()?
        .into_iter()
        .find(|display| display.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "display not found"))
}

pub fn display_for_window(window_id: &str) -> io::Result<DisplayInfo> {
    let window = resolve_window(window_id)?;
    let hwnd = window
        .hwnd()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid window id"))?;
    let monitor = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    let target = monitor.0 as isize;
    let target_id = display_id_for_handle(target);
    enumerate_displays()?
        .into_iter()
        .find(|display| target_id == display.id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "window display not found"))
}

fn display_info(raw: isize) -> io::Result<DisplayInfo> {
    let monitor = HMONITOR(raw as *mut _);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let ok =
        unsafe { GetMonitorInfoW(monitor, std::ptr::from_mut(&mut info).cast::<MONITORINFO>()) };
    if !ok.as_bool() {
        return Err(io::Error::last_os_error());
    }
    let name = utf16_z(&info.szDevice);
    let mut dpi_x = 96;
    let mut dpi_y = 96;
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_err() {
        dpi_x = 96;
    }
    Ok(DisplayInfo {
        id: display_id_for_name(&name),
        name,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        bounds: native_rect(info.monitorInfo.rcMonitor),
        work_area: native_rect(info.monitorInfo.rcWork),
        dpi: dpi_x,
        topology_generation: String::new(),
    })
}

fn display_id_for_handle(raw: isize) -> String {
    display_info(raw)
        .map(|display| display.id)
        .unwrap_or_else(|_| format!("display:{raw:x}"))
}

fn display_id_for_name(name: &str) -> String {
    format!("display:{}", name.to_ascii_lowercase())
}

fn topology_generation(displays: &[DisplayInfo]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for display in displays {
        let value = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{};",
            display.id,
            display.primary,
            display.bounds.left,
            display.bounds.top,
            display.bounds.right,
            display.bounds.bottom,
            display.work_area.left,
            display.work_area.top,
            display.work_area.right,
            display.work_area.bottom,
            display.dpi,
        );
        for byte in value.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
    }
    format!("topology:{hash:016x}")
}

fn native_rect(value: RECT) -> NativeRect {
    NativeRect {
        left: value.left,
        top: value.top,
        right: value.right,
        bottom: value.bottom,
    }
}

fn utf16_z(value: &[u16]) -> String {
    let length = value
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(value.len());
    String::from_utf16_lossy(&value[..length])
}

unsafe extern "system" fn enum_monitor(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let handles = unsafe { &mut *(data.0 as *mut Vec<isize>) };
    handles.push(monitor.0 as isize);
    BOOL(1)
}

fn windows_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{display_id_for_name, topology_generation, DisplayInfo};
    use crate::NativeRect;

    fn display(id: &str, left: i32, dpi: u32) -> DisplayInfo {
        DisplayInfo {
            id: id.into(),
            name: id.into(),
            primary: left == 0,
            bounds: NativeRect {
                left,
                top: 0,
                right: left + 1920,
                bottom: 1080,
            },
            work_area: NativeRect {
                left,
                top: 0,
                right: left + 1920,
                bottom: 1040,
            },
            dpi,
            topology_generation: String::new(),
        }
    }

    #[test]
    fn display_ids_are_canonical_and_topology_tracks_geometry() {
        assert_eq!(
            display_id_for_name(r"\\.\DISPLAY2"),
            r"display:\\.\display2"
        );
        let left = display("left", -1920, 144);
        let primary = display("primary", 0, 96);
        let generation = topology_generation(&[left.clone(), primary.clone()]);
        assert_eq!(generation, topology_generation(&[left, primary.clone()]));
        assert_ne!(generation, topology_generation(&[primary]));
        assert_ne!(
            generation,
            topology_generation(&[display("left", -1920, 96), display("primary", 0, 96)])
        );
    }
}
