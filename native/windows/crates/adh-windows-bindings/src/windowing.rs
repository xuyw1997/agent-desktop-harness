use std::io;
use std::path::Path;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, ACTIVATEOPTIONS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
};

use crate::control_overlay::CONTROL_OVERLAY_CLASS_NAME;
use crate::NativeRect;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowInfo {
    pub id: String,
    pub process_id: u32,
    pub title: String,
    pub class_name: String,
    pub app_id: String,
    pub executable_path: Option<String>,
    pub visible: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub bounds: NativeRect,
    pub dpi: u32,
}

impl WindowInfo {
    #[must_use]
    pub fn hwnd(&self) -> Option<isize> {
        parse_window_id(&self.id)
    }
}

pub fn initialize_per_monitor_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    // SAFETY: this is a process-wide initialization call made during driver startup.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub fn enumerate_windows() -> io::Result<Vec<WindowInfo>> {
    let mut handles = Vec::<isize>::new();
    // SAFETY: the callback stores HWND values in the live vector referenced by LPARAM.
    unsafe {
        EnumWindows(
            Some(enum_window),
            LPARAM(std::ptr::from_mut(&mut handles) as isize),
        )
        .map_err(windows_error)?;
    }
    Ok(handles
        .into_iter()
        .filter_map(|value| window_info(HWND(value as *mut _)).ok())
        .filter(listed_window)
        .collect())
}

fn listed_window(window: &WindowInfo) -> bool {
    window.visible && !window.title.trim().is_empty() && !is_internal_control_overlay(window)
}

pub fn resolve_window(id: &str) -> io::Result<WindowInfo> {
    let raw = parse_window_id(id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid window id"))?;
    let window = window_info(HWND(raw as *mut _))?;
    if is_internal_control_overlay(&window) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "window is internal to ADH",
        ));
    }
    Ok(window)
}

fn is_internal_control_overlay(window: &WindowInfo) -> bool {
    window
        .class_name
        .eq_ignore_ascii_case(CONTROL_OVERLAY_CLASS_NAME)
}

pub fn foreground_window() -> io::Result<WindowInfo> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "foreground window is unavailable",
        ));
    }
    window_info(hwnd)
}

pub fn activate_application(aumid: &str, arguments: &[String]) -> io::Result<u32> {
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninitialize = initialized.is_ok();
    if initialized.is_err() && initialized.0 != 0x8001_0106u32 as i32 {
        return Err(io::Error::other(format!(
            "COM initialization failed: 0x{:08x}",
            initialized.0 as u32
        )));
    }
    let result = (|| {
        let manager: IApplicationActivationManager = unsafe {
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_INPROC_SERVER)
                .map_err(windows_error)?
        };
        let aumid = wide(aumid);
        let command_line = wide(&quote_arguments(arguments));
        unsafe {
            manager
                .ActivateApplication(
                    PCWSTR(aumid.as_ptr()),
                    PCWSTR(command_line.as_ptr()),
                    ACTIVATEOPTIONS(0),
                )
                .map_err(windows_error)
        }
    })();
    if should_uninitialize {
        unsafe { CoUninitialize() };
    }
    result
}

#[must_use]
pub fn window_id(hwnd: isize) -> String {
    format!("hwnd:{:016x}", hwnd as usize)
}

#[must_use]
pub fn parse_window_id(id: &str) -> Option<isize> {
    let value = id.strip_prefix("hwnd:")?;
    usize::from_str_radix(value, 16)
        .ok()
        .map(|value| value as isize)
}

unsafe extern "system" fn enum_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let handles = unsafe { &mut *(lparam.0 as *mut Vec<isize>) };
    handles.push(hwnd.0 as isize);
    BOOL(1)
}

fn window_info(hwnd: HWND) -> io::Result<WindowInfo> {
    // SAFETY: hwnd comes from EnumWindows or a validated opaque id.
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    // SAFETY: hwnd comes from EnumWindows or a validated opaque id.
    let minimized = unsafe { IsIconic(hwnd).as_bool() };
    // SAFETY: hwnd comes from EnumWindows or a validated opaque id.
    let maximized = unsafe { IsZoomed(hwnd).as_bool() };
    let title = window_text(hwnd);
    let class_name = class_name(hwnd);
    let mut process_id = 0;
    // SAFETY: process_id points to writable storage.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process_id)) };
    if process_id == 0 {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "window process is unavailable",
        ));
    }
    let executable_path = process_image_path(process_id);
    let app_id = executable_path
        .as_deref()
        .and_then(|value| Path::new(value).file_name())
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| format!("pid:{process_id}"));
    Ok(WindowInfo {
        id: window_id(hwnd.0 as isize),
        process_id,
        title,
        class_name,
        app_id,
        executable_path,
        visible,
        minimized,
        maximized,
        bounds: extended_frame_bounds(hwnd)?,
        // SAFETY: hwnd identifies a current top-level window.
        dpi: unsafe { GetDpiForWindow(hwnd) }.max(96),
    })
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: hwnd identifies a top-level window.
    let length = unsafe { GetWindowTextLengthW(hwnd) }.max(0) as usize;
    let mut buffer = vec![0u16; length.saturating_add(1).max(2)];
    // SAFETY: buffer is writable and NUL space is included.
    let read = unsafe { GetWindowTextW(hwnd, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..read])
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = vec![0u16; 512];
    // SAFETY: buffer is writable.
    let read = unsafe { GetClassNameW(hwnd, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..read])
}

fn extended_frame_bounds(hwnd: HWND) -> io::Result<NativeRect> {
    let mut rect = RECT::default();
    // SAFETY: rect points to writable storage of the documented size.
    let dwm = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut rect).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if dwm.is_err() {
        // SAFETY: rect points to writable storage.
        unsafe { GetWindowRect(hwnd, &mut rect).map_err(windows_error)? };
    }
    let result = NativeRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };
    if result.width() == 0 || result.height() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "window has empty bounds",
        ));
    }
    Ok(result)
}

fn process_image_path(process_id: u32) -> Option<String> {
    // SAFETY: a concrete PID is supplied and the handle is not inheritable.
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok()?;
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: buffer and length describe writable UTF-16 storage.
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(process) };
    result
        .ok()
        .map(|()| String::from_utf16_lossy(&buffer[..length as usize]))
}

fn windows_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn quote_arguments(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|argument| {
            if argument.is_empty() || argument.chars().any(char::is_whitespace) {
                format!("\"{}\"", argument.replace('"', "\\\""))
            } else {
                argument.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{
        listed_window, parse_window_id, quote_arguments, resolve_window, window_id, WindowInfo,
    };
    use crate::NativeRect;

    fn candidate(visible: bool, minimized: bool, title: &str) -> WindowInfo {
        WindowInfo {
            id: window_id(0x1234),
            process_id: 1,
            title: title.into(),
            class_name: "Notepad".into(),
            app_id: "notepad.exe".into(),
            executable_path: None,
            visible,
            minimized,
            maximized: false,
            bounds: NativeRect {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            },
            dpi: 96,
        }
    }

    #[test]
    fn opaque_window_ids_round_trip_without_exposing_decimal_hwnd() {
        let id = window_id(0x1234);
        assert_eq!(id, "hwnd:0000000000001234");
        assert_eq!(parse_window_id(&id), Some(0x1234));
        assert_eq!(parse_window_id("1234"), None);
    }

    #[test]
    fn aumid_arguments_are_passed_as_literal_tokens() {
        assert_eq!(
            quote_arguments(&["alpha".into(), "two words".into()]),
            "alpha \"two words\""
        );
    }

    #[test]
    fn hidden_and_untitled_windows_are_omitted_but_minimized_windows_remain() {
        assert!(!listed_window(&candidate(false, false, "Hidden")));
        assert!(!listed_window(&candidate(true, false, "  ")));
        assert!(listed_window(&candidate(true, true, "Minimized")));
    }

    #[test]
    fn trusted_control_overlay_is_never_exposed_as_a_target_window() {
        let mut overlay = candidate(true, false, "ADH computer control indicator");
        overlay.class_name = crate::control_overlay::CONTROL_OVERLAY_CLASS_NAME.into();
        overlay.app_id = "adhd.exe".into();
        assert!(!listed_window(&overlay));
    }

    #[test]
    fn closed_or_stale_window_handles_fail_resolution() {
        assert!(resolve_window("hwnd:ffffffffffffffff").is_err());
    }
}
