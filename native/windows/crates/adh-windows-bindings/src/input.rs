use std::io;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::System::StationsAndDesktops::{
    OpenInputDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS,
    DESKTOP_SWITCHDESKTOP,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, IsWindowEnabled, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
    INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_LBUTTON, VK_MBUTTON,
    VK_MENU, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetAncestor, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo,
    GetLastActivePopup, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SendMessageTimeoutW, SetCursorPos, SetForegroundWindow, SetWindowPos, ShowWindow,
    WindowFromPoint, GA_ROOT, GUITHREADINFO, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, WM_NCHITTEST,
};

use crate::window_id;

const WHEEL_DELTA: i32 = 120;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForegroundState {
    pub before_window_id: Option<String>,
    pub after_window_id: Option<String>,
    pub changed: bool,
    pub verified: bool,
}

pub fn input_desktop_available() -> io::Result<bool> {
    match unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(DESKTOP_READOBJECTS.0 | DESKTOP_SWITCHDESKTOP.0),
        )
    } {
        Ok(_desktop) => Ok(true),
        Err(error) if error.code().0 as u32 == 0x8007_0005 => Ok(false),
        Err(error) => Err(windows_error(error)),
    }
}

pub fn ensure_foreground(raw: isize) -> io::Result<ForegroundState> {
    let target = HWND(raw as *mut _);
    let before = unsafe { GetForegroundWindow() };
    if before == target && !target.0.is_null() && !unsafe { IsIconic(target) }.as_bool() {
        return Ok(foreground_state(before, target));
    }
    unsafe {
        if should_restore_before_foreground(IsIconic(target).as_bool()) {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
    }
    thread::sleep(Duration::from_millis(80));
    let mut after = unsafe { GetForegroundWindow() };
    if after != target {
        let current_thread = unsafe { GetCurrentThreadId() };
        let target_thread = unsafe { GetWindowThreadProcessId(target, None) };
        let foreground_thread = unsafe { GetWindowThreadProcessId(after, None) };
        let attached_foreground = foreground_thread != 0
            && foreground_thread != current_thread
            && unsafe { AttachThreadInput(current_thread, foreground_thread, true) }.as_bool();
        let attached_target = target_thread != 0
            && target_thread != current_thread
            && target_thread != foreground_thread
            && unsafe { AttachThreadInput(current_thread, target_thread, true) }.as_bool();
        unsafe {
            let _ = BringWindowToTop(target);
            let _ = SetForegroundWindow(target);
            if attached_target {
                let _ = AttachThreadInput(current_thread, target_thread, false);
            }
            if attached_foreground {
                let _ = AttachThreadInput(current_thread, foreground_thread, false);
            }
        }
        thread::sleep(Duration::from_millis(80));
        after = unsafe { GetForegroundWindow() };
    }
    if after == target {
        Ok(foreground_state(before, target))
    } else {
        Err(io::Error::other(
            "foreground window did not change to the action target",
        ))
    }
}

fn foreground_state(before: HWND, target: HWND) -> ForegroundState {
    ForegroundState {
        before_window_id: valid_window_id(before),
        after_window_id: valid_window_id(target),
        changed: before != target,
        verified: true,
    }
}

fn hidden_foreground(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
        && (rect.right <= rect.left || rect.bottom <= rect.top)
    {
        return true;
    }
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            4,
        )
    }
    .is_ok()
        && cloaked != 0
}

fn nchittest_caption(hwnd: HWND, packed_point: isize) -> bool {
    let mut hit = 0usize;
    unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NCHITTEST,
            WPARAM(0),
            LPARAM(packed_point),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            30,
            Some(&mut hit),
        )
    }
    .0 != 0
        && hit == HTCAPTION as usize
}

fn caption_at(target: HWND, point: POINT) -> bool {
    let (Ok(x), Ok(y)) = (i16::try_from(point.x), i16::try_from(point.y)) else {
        return false;
    };
    let hit_hwnd = unsafe { WindowFromPoint(point) };
    if hit_hwnd.0.is_null()
        || (hit_hwnd != target && unsafe { GetAncestor(hit_hwnd, GA_ROOT) } != target)
    {
        return false;
    }
    let packed = (u32::from(x as u16) | (u32::from(y as u16) << 16)) as isize;
    nchittest_caption(target, packed)
        || (hit_hwnd != target && nchittest_caption(hit_hwnd, packed))
}

fn visible_window_bounds(target: HWND) -> io::Result<RECT> {
    let mut bounds = RECT::default();
    let dwm = unsafe {
        DwmGetWindowAttribute(
            target,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut bounds).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if dwm.is_err() || bounds.right <= bounds.left || bounds.bottom <= bounds.top {
        unsafe { GetWindowRect(target, &mut bounds) }.map_err(windows_error)?;
    }
    Ok(bounds)
}

fn caption_probe_points(bounds: RECT) -> Vec<POINT> {
    let width = bounds.right.saturating_sub(bounds.left);
    let height = bounds.bottom.saturating_sub(bounds.top);
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    // Keep horizontal probes strictly inside [18%, 80%] of width to stay clear of the
    // top-left system menu / app icon and top-right minimize/maximize/close buttons,
    // while covering draggable gaps on custom titlebars (e.g. Electron/Chromium/WinUI3).
    const X_PERCENTS: [i32; 9] = [50, 72, 35, 80, 25, 62, 42, 76, 18];
    const Y_OFFSETS: [i32; 4] = [16, 10, 24, 30];
    let mut points = Vec::with_capacity(X_PERCENTS.len() * Y_OFFSETS.len());
    for dy in Y_OFFSETS {
        if dy >= height {
            continue;
        }
        let y = bounds.top.saturating_add(dy);
        for pct in X_PERCENTS {
            let x = bounds.left.saturating_add(width.saturating_mul(pct) / 100);
            if x > bounds.left && x < bounds.right {
                points.push(POINT { x, y });
            }
        }
    }
    points
}

fn is_recoverable_foreground(before_null: bool, before_hidden: bool, before_pid: u32, target_pid: u32) -> bool {
    before_null
        || before_hidden
        || (before_pid != 0 && target_pid != 0 && before_pid != target_pid)
}

fn pointer_idle() -> bool {
    let mut gui = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(0, &mut gui) }.is_ok()
        && gui.hwndCapture.0.is_null()
        && gui.hwndMenuOwner.0.is_null()
        && gui.hwndMoveSize.0.is_null()
        && [VK_LBUTTON, VK_MBUTTON, VK_RBUTTON]
            .iter()
            .all(|vk| unsafe { GetAsyncKeyState(i32::from(vk.0)) } >= 0)
}

fn window_pid(hwnd: HWND) -> u32 {
    if hwnd.0.is_null() {
        return 0;
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

fn find_caption_point(target: HWND) -> io::Result<Option<POINT>> {
    let bounds = visible_window_bounds(target)?;
    for point in caption_probe_points(bounds) {
        if caption_at(target, point) {
            return Ok(Some(point));
        }
    }
    Ok(None)
}

fn raise_above_normal_windows(target: HWND) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe {
        let _ = SetWindowPos(target, HWND_TOPMOST, 0, 0, 0, 0, flags);
        let _ = SetWindowPos(target, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
    }
}

/// Recover an explicit focus request when Windows' foreground lock rejected SetForegroundWindow
/// (e.g., an invisible shell notification window or another app's window holds the foreground).
/// Only a visible, enabled target with no blocking owned popup and an exposed non-client caption
/// can receive the activation click.
pub fn focus_exposed_caption(raw: isize) -> io::Result<ForegroundState> {
    let target = HWND(raw as *mut _);
    let before = unsafe { GetForegroundWindow() };
    let failed = || io::Error::other("foreground window did not change to the action target");
    let target_pid = window_pid(target);
    let before_pid = window_pid(before);
    let recoverable_foreground = is_recoverable_foreground(
        before.0.is_null(),
        hidden_foreground(before),
        before_pid,
        target_pid,
    );
    if !recoverable_foreground
        || !pointer_idle()
        || !unsafe { IsWindowVisible(target) }.as_bool()
        || !unsafe { IsWindowEnabled(target) }.as_bool()
        || unsafe { GetLastActivePopup(target) } != target
    {
        return Err(failed());
    }
    let point = match find_caption_point(target)? {
        Some(point) => point,
        None => {
            // Another normal window may occlude the target's caption while a foreground lock is active.
            // Raise above normal windows without activating, then verify an exposed HTCAPTION point.
            raise_above_normal_windows(target);
            thread::sleep(Duration::from_millis(20));
            match find_caption_point(target)? {
                Some(point) => point,
                None => return Err(failed()),
            }
        }
    };
    let mut previous = POINT::default();
    unsafe { GetCursorPos(&mut previous) }.map_err(windows_error)?;
    unsafe { SetCursorPos(point.x, point.y) }.map_err(windows_error)?;
    let mut current = POINT::default();
    let at_point = || {
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor) }.is_ok() && cursor == point
    };
    let click = if at_point()
        && pointer_idle()
        && unsafe { GetForegroundWindow() } == before
        && unsafe { GetLastActivePopup(target) } == target
        && caption_at(target, point)
    {
        send_exact(
            &[
                mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
                mouse_input(MOUSEEVENTF_LEFTUP, 0),
            ],
            &[mouse_input(MOUSEEVENTF_LEFTUP, 0)],
        )
    } else {
        Err(failed())
    };
    // Allow the target thread to process the activation before moving the pointer back.
    for _ in 0..12 {
        if click.is_err() || unsafe { GetForegroundWindow() } == target {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if unsafe { GetCursorPos(&mut current) }.is_ok() && current == point {
        let _ = unsafe { SetCursorPos(previous.x, previous.y) };
    }
    click?;
    if unsafe { GetForegroundWindow() } == target {
        return Ok(foreground_state(before, target));
    }
    Err(failed())
}

/// Last-resort non-modal foreground recovery for frameless/custom-titlebar windows (e.g.,
/// Electron/Chromium) when Windows' foreground lock rejects SetForegroundWindow and no exposed
/// HTCAPTION drag point is available. Holds VK_MENU momentarily across SetForegroundWindow so
/// Windows permits the foreground transfer, then immediately releases VK_MENU.
pub fn focus_with_alt_unlock(raw: isize) -> io::Result<ForegroundState> {
    let target = HWND(raw as *mut _);
    let before = unsafe { GetForegroundWindow() };
    let failed = || io::Error::other("foreground window did not change to the action target");
    if target.0.is_null() {
        return Err(failed());
    }
    let target_pid = window_pid(target);
    let before_pid = window_pid(before);
    let recoverable_foreground = is_recoverable_foreground(
        before.0.is_null(),
        hidden_foreground(before),
        before_pid,
        target_pid,
    );
    if !recoverable_foreground
        || !pointer_idle()
        || unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0
        || !unsafe { IsWindowVisible(target) }.as_bool()
        || !unsafe { IsWindowEnabled(target) }.as_bool()
        || unsafe { GetLastActivePopup(target) } != target
    {
        return Err(failed());
    }
    let alt_down = key_input(VK_MENU, false);
    let alt_up = key_input(VK_MENU, true);
    send_exact(&[alt_down], &[alt_up])?;
    unsafe {
        if should_restore_before_foreground(IsIconic(target).as_bool()) {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
    }
    let _ = send_exact(&[alt_up], &[]);
    for _ in 0..12 {
        if unsafe { GetForegroundWindow() } == target {
            return Ok(foreground_state(before, target));
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(failed())
}

fn should_restore_before_foreground(minimized: bool) -> bool {
    minimized
}

pub fn send_mouse_click(x: i32, y: i32) -> io::Result<()> {
    unsafe { SetCursorPos(x, y) }.map_err(windows_error)?;
    let inputs = [
        mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
        mouse_input(MOUSEEVENTF_LEFTUP, 0),
    ];
    send_exact(&inputs, &[mouse_input(MOUSEEVENTF_LEFTUP, 0)])
}

pub fn send_mouse_move(x: i32, y: i32) -> io::Result<()> {
    unsafe { SetCursorPos(x, y) }.map_err(windows_error)
}

pub fn send_mouse_double_click(x: i32, y: i32) -> io::Result<()> {
    unsafe { SetCursorPos(x, y) }.map_err(windows_error)?;
    let click = [
        mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
        mouse_input(MOUSEEVENTF_LEFTUP, 0),
    ];
    let release = [mouse_input(MOUSEEVENTF_LEFTUP, 0)];
    send_exact(&click, &release)?;
    thread::sleep(Duration::from_millis(50));
    send_exact(&click, &release)
}

pub fn send_mouse_drag(start: (i32, i32), end: (i32, i32)) -> io::Result<()> {
    unsafe { SetCursorPos(start.0, start.1) }.map_err(windows_error)?;
    // Let the target window process WM_MOUSEMOVE at the drag origin before pressing the button.
    thread::sleep(Duration::from_millis(15));
    let release = [mouse_input(MOUSEEVENTF_LEFTUP, 0)];
    send_exact(&[mouse_input(MOUSEEVENTF_LEFTDOWN, 0)], &release)?;
    const STEPS: i64 = 16;
    for step in 1..=STEPS {
        let point = (
            interpolate(start.0, end.0, step, STEPS),
            interpolate(start.1, end.1, step, STEPS),
        );
        if let Err(error) = unsafe { SetCursorPos(point.0, point.1) }.map_err(windows_error) {
            let _ = send_exact(&release, &[]);
            return Err(error);
        }
        thread::sleep(Duration::from_millis(8));
    }
    thread::sleep(Duration::from_millis(15));
    send_exact(&release, &[])
}

fn unicode_char_inputs(ch: char) -> (Vec<INPUT>, Vec<INPUT>) {
    let mut buf = [0_u16; 2];
    let units = ch.encode_utf16(&mut buf);
    let mut inputs = Vec::with_capacity(units.len() * 2);
    let mut releases = Vec::with_capacity(units.len());
    for &unit in units.iter() {
        inputs.push(unicode_input(unit, false));
        inputs.push(unicode_input(unit, true));
        releases.push(unicode_input(unit, true));
    }
    (inputs, releases)
}

pub fn send_text_input(text: &str) -> io::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let (inputs, releases) = unicode_char_inputs(ch);
        send_exact(&inputs, &releases)?;
        if chars.peek().is_some() {
            thread::sleep(Duration::from_millis(2));
        }
    }
    // Give the foreground app's message loop/TSF a brief moment to drain typed characters
    // before a subsequent key chord (such as CTRL+A / RETURN) executes.
    thread::sleep(Duration::from_millis(15));
    Ok(())
}

pub fn send_key_tokens(tokens: &[String]) -> io::Result<()> {
    for (index, token) in tokens.iter().enumerate() {
        if token == "+" {
            send_text_input(token)?;
        } else if token.contains('+') || virtual_key(token).is_some() {
            send_chord(token)?;
        } else {
            send_text_input(token)?;
        }
        if index + 1 < tokens.len() {
            thread::sleep(Duration::from_millis(20));
        }
    }
    Ok(())
}

pub fn send_wheel_input(x: i32, y: i32, dx: f64, dy: f64) -> io::Result<()> {
    unsafe { SetCursorPos(x, y) }.map_err(windows_error)?;
    let mut inputs = Vec::new();
    if dy != 0.0 {
        inputs.push(mouse_input(MOUSEEVENTF_WHEEL, wheel_units(-dy) as u32));
    }
    if dx != 0.0 {
        inputs.push(mouse_input(MOUSEEVENTF_HWHEEL, wheel_units(dx) as u32));
    }
    send_exact(&inputs, &[])
}

fn send_chord(value: &str) -> io::Result<()> {
    let keys = parse_chord(value)?;
    let mut inputs = keys
        .iter()
        .copied()
        .map(|key| key_input(key, false))
        .collect::<Vec<_>>();
    inputs.extend(keys.iter().rev().copied().map(|key| key_input(key, true)));
    let releases = keys
        .iter()
        .rev()
        .copied()
        .map(|key| key_input(key, true))
        .collect::<Vec<_>>();
    send_exact(&inputs, &releases)
}

fn parse_chord(value: &str) -> io::Result<Vec<VIRTUAL_KEY>> {
    let parts = value.split('+').collect::<Vec<_>>();
    if parts.iter().any(|part| virtual_key(part).is_none()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "unknown key token in {value}; use the named token PLUS for a plus key inside a chord"
            ),
        ));
    }
    Ok(parts
        .iter()
        .map(|part| virtual_key(part).expect("validated"))
        .collect::<Vec<_>>())
}

fn send_exact(inputs: &[INPUT], releases: &[INPUT]) -> io::Result<()> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) } as usize;
    if sent == inputs.len() {
        return Ok(());
    }
    if !releases.is_empty() {
        let _ = unsafe { SendInput(releases, std::mem::size_of::<INPUT>() as i32) };
    }
    Err(io::Error::last_os_error())
}

fn is_extended_key(key: VIRTUAL_KEY) -> bool {
    matches!(
        key.0,
        0x21..=0x28 // PageUp, PageDown, End, Home, Left, Up, Right, Down
            | 0x2D  // Insert
            | 0x2E  // Delete
            | 0x5B  // Left Win
            | 0x5C  // Right Win
            | 0xA3  // Right Control
            | 0xA5  // Right Alt
    )
}

fn key_flags(key: VIRTUAL_KEY, up: bool) -> KEYBD_EVENT_FLAGS {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if is_extended_key(key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    flags
}

fn key_input(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: key_flags(key, up),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: if up {
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                } else {
                    KEYEVENTF_UNICODE
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse_input(
    flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
    data: u32,
) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn virtual_key(value: &str) -> Option<VIRTUAL_KEY> {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.len() == 1 {
        let byte = normalized.as_bytes()[0];
        if byte.is_ascii_alphanumeric() {
            return Some(VIRTUAL_KEY(u16::from(byte.to_ascii_uppercase())));
        }
    }
    let code = match normalized.as_str() {
        "control" | "control_l" | "ctrl" => 0xA2,
        "control_r" => 0xA3,
        "shift" | "shift_l" => 0xA0,
        "shift_r" => 0xA1,
        "alt" | "alt_l" => 0xA4,
        "alt_r" => 0xA5,
        "win" | "win_l" | "meta" => 0x5B,
        "win_r" => 0x5C,
        "return" | "enter" => 0x0D,
        "escape" | "esc" => 0x1B,
        "tab" => 0x09,
        "space" => 0x20,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "page_up" | "pageup" => 0x21,
        "page_down" | "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "plus" | "equal" | "equals" | "oem_plus" => 0xBB,
        "minus" | "oem_minus" => 0xBD,
        "numpad_add" | "add" => 0x6B,
        "numpad_subtract" | "subtract" => 0x6D,
        value if value.starts_with('f') => {
            let number = value[1..].parse::<u16>().ok()?;
            if !(1..=24).contains(&number) {
                return None;
            }
            0x70 + number - 1
        }
        _ => return None,
    };
    Some(VIRTUAL_KEY(code))
}

fn wheel_units(value: f64) -> i32 {
    let steps = (value.abs() / f64::from(WHEEL_DELTA)).ceil().max(1.0) as i32;
    value.signum() as i32 * steps * WHEEL_DELTA
}

fn interpolate(start: i32, end: i32, step: i64, steps: i64) -> i32 {
    let start = i64::from(start);
    let delta = i64::from(end) - start;
    i32::try_from(start + delta * step / steps).unwrap_or(if delta < 0 {
        i32::MIN
    } else {
        i32::MAX
    })
}

fn valid_window_id(hwnd: HWND) -> Option<String> {
    (!hwnd.0.is_null()).then(|| window_id(hwnd.0 as isize))
}

fn windows_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{
        caption_probe_points, interpolate, is_extended_key, is_recoverable_foreground, key_flags,
        parse_chord, should_restore_before_foreground, unicode_char_inputs, virtual_key,
        wheel_units, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, RECT,
    };

    #[test]
    fn foregrounding_preserves_normal_and_maximized_window_show_state() {
        assert!(!should_restore_before_foreground(false));
        assert!(should_restore_before_foreground(true));
    }

    #[test]
    fn key_mapper_covers_single_chord_and_named_keys() {
        assert_eq!(virtual_key("s").unwrap().0, b'S' as u16);
        assert_eq!(virtual_key("Control_L").unwrap().0, 0xA2);
        assert_eq!(virtual_key("Return").unwrap().0, 0x0D);
        assert_eq!(virtual_key("PLUS").unwrap().0, 0xBB);
        assert_eq!(virtual_key("MINUS").unwrap().0, 0xBD);
        assert_eq!(virtual_key("NUMPAD_ADD").unwrap().0, 0x6B);
        assert_eq!(virtual_key("F24").unwrap().0, 0x87);
        assert!(virtual_key("F25").is_none());
    }

    #[test]
    fn chord_parser_uses_named_plus_and_rejects_empty_tokens() {
        let chord = parse_chord("CTRL+PLUS").unwrap();
        assert_eq!(
            chord.iter().map(|key| key.0).collect::<Vec<_>>(),
            [0xA2, 0xBB]
        );
        assert_eq!(
            parse_chord("CTRL++").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn wheel_direction_and_minimum_step_are_stable() {
        assert_eq!(wheel_units(1.0), 120);
        assert_eq!(wheel_units(-1.0), -120);
        assert_eq!(wheel_units(240.0), 240);
    }

    #[test]
    fn extended_navigation_and_delete_keys_set_extended_flag() {
        for name in [
            "LEFT", "RIGHT", "UP", "DOWN", "HOME", "END", "PAGE_UP", "PAGE_DOWN", "INSERT",
            "DELETE", "WIN", "WIN_R", "CONTROL_R", "ALT_R",
        ] {
            let key = virtual_key(name).unwrap();
            assert!(is_extended_key(key), "{name} should be extended");
            assert_eq!(key_flags(key, false), KEYEVENTF_EXTENDEDKEY);
            assert_eq!(key_flags(key, true), KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
        }
        for name in ["A", "SHIFT", "CTRL", "ALT", "RETURN", "BACKSPACE", "F12"] {
            let key = virtual_key(name).unwrap();
            assert!(!is_extended_key(key), "{name} should not be extended");
            assert_eq!(key_flags(key, false).0, 0);
            assert_eq!(key_flags(key, true), KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn unicode_char_inputs_handles_bmp_and_surrogate_pairs() {
        let (bmp_in, bmp_rel) = unicode_char_inputs('中');
        assert_eq!(bmp_in.len(), 2);
        assert_eq!(bmp_rel.len(), 1);
        let (emoji_in, emoji_rel) = unicode_char_inputs('😀');
        assert_eq!(emoji_in.len(), 4);
        assert_eq!(emoji_rel.len(), 2);
    }

    #[test]
    fn drag_interpolation_reaches_both_directions_without_overflow() {
        assert_eq!(interpolate(10, 26, 8, 16), 18);
        assert_eq!(interpolate(26, 10, 16, 16), 10);
    }

    #[test]
    fn caption_probes_stay_within_safe_titlebar_band_and_recover_null_foreground() {
        let rect = RECT {
            left: 100,
            top: 50,
            right: 1380,
            bottom: 770,
        };
        let pts = caption_probe_points(rect);
        assert!(!pts.is_empty());
        for pt in &pts {
            assert!(pt.x >= 100 + 200 && pt.x <= 1380 - 200, "x out of safe band: {}", pt.x);
            assert!(pt.y >= 50 + 10 && pt.y <= 50 + 30, "y out of titlebar band: {}", pt.y);
        }
        assert!(is_recoverable_foreground(true, false, 0, 1234));
        assert!(is_recoverable_foreground(false, true, 1234, 1234));
        assert!(is_recoverable_foreground(false, false, 999, 1234));
        assert!(!is_recoverable_foreground(false, false, 1234, 1234));
    }
}
