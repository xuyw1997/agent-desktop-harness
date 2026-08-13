use std::io;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::StationsAndDesktops::{
    OpenInputDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS,
    DESKTOP_SWITCHDESKTOP,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, SetCursorPos,
    SetForegroundWindow, ShowWindow, SW_RESTORE,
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
    let verified = after == target;
    let state = ForegroundState {
        before_window_id: valid_window_id(before),
        after_window_id: valid_window_id(after),
        changed: before != after,
        verified,
    };
    if verified {
        Ok(state)
    } else {
        Err(io::Error::other(
            "foreground window did not change to the action target",
        ))
    }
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
    send_exact(&release, &[])
}

pub fn send_text_input(text: &str) -> io::Result<()> {
    let mut inputs = Vec::new();
    for unit in text.encode_utf16() {
        inputs.push(unicode_input(unit, false));
        inputs.push(unicode_input(unit, true));
    }
    let releases = text
        .encode_utf16()
        .map(|unit| unicode_input(unit, true))
        .collect::<Vec<_>>();
    send_exact(&inputs, &releases)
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

fn key_input(key: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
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
        interpolate, parse_chord, should_restore_before_foreground, virtual_key, wheel_units,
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
    fn drag_interpolation_reaches_both_directions_without_overflow() {
        assert_eq!(interpolate(10, 26, 8, 16), 18);
        assert_eq!(interpolate(26, 10, 16, 16), 10);
    }
}
