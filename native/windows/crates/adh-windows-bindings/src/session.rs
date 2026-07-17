use std::io;

use crate::sys;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessSecurity {
    pub integrity: String,
    pub elevated: bool,
    pub uiaccess: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WindowsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionIdentity {
    pub user_sid: String,
    pub terminal_session_id: u32,
    pub window_station: String,
    pub desktop: String,
    pub interactive: bool,
    pub rdp: bool,
}

impl SessionIdentity {
    #[must_use]
    pub fn pipe_name(&self, dev: bool) -> String {
        let prefix = if dev {
            "adh-dev-session"
        } else {
            "adh-session"
        };
        format!(
            r"\\.\pipe\{prefix}-{}-{}",
            self.user_sid, self.terminal_session_id
        )
    }

    #[must_use]
    pub fn driver_pipe_name(&self, dev: bool) -> String {
        let prefix = if dev {
            "adh-driver-dev-session"
        } else {
            "adh-driver-session"
        };
        format!(
            r"\\.\pipe\{prefix}-{}-{}",
            self.user_sid, self.terminal_session_id
        )
    }

    #[must_use]
    pub fn mutex_name(&self, dev: bool) -> String {
        let prefix = if dev { "adh-dev-daemon" } else { "adh-daemon" };
        format!(
            r"Local\{prefix}-{}-{}",
            self.user_sid, self.terminal_session_id
        )
    }
}

pub fn current_session_identity() -> io::Result<SessionIdentity> {
    let user_sid = sys::current_user_sid()?;
    let terminal_session_id = sys::current_terminal_session_id()?;
    let window_station = sys::current_window_station_name()?;
    let desktop = sys::current_desktop_name()?;
    let interactive =
        window_station.eq_ignore_ascii_case("WinSta0") && desktop.eq_ignore_ascii_case("Default");
    Ok(SessionIdentity {
        user_sid,
        terminal_session_id,
        window_station,
        desktop,
        interactive,
        rdp: sys::is_remote_session(),
    })
}

pub fn current_process_security() -> io::Result<ProcessSecurity> {
    sys::current_process_security()
}

pub fn process_security(process_id: u32) -> io::Result<ProcessSecurity> {
    sys::process_security(process_id)
}

pub fn current_windows_version() -> io::Result<WindowsVersion> {
    sys::current_windows_version()
}

pub fn process_is_running(process_id: u32) -> io::Result<bool> {
    sys::process_is_running(process_id)
}

#[cfg(test)]
mod tests {
    use super::SessionIdentity;

    fn session(id: u32) -> SessionIdentity {
        SessionIdentity {
            user_sid: "S-1-5-21-100".into(),
            terminal_session_id: id,
            window_station: "WinSta0".into(),
            desktop: "Default".into(),
            interactive: true,
            rdp: false,
        }
    }

    #[test]
    fn pipe_identity_separates_terminal_sessions_for_same_sid() {
        assert_ne!(session(1).pipe_name(true), session(2).pipe_name(true));
        assert!(session(1).pipe_name(true).contains("S-1-5-21-100-1"));
    }

    #[test]
    fn release_and_dev_names_do_not_collide() {
        assert_ne!(session(1).pipe_name(true), session(1).pipe_name(false));
        assert_ne!(session(1).mutex_name(true), session(1).mutex_name(false));
        assert_ne!(
            session(1).pipe_name(true),
            session(1).driver_pipe_name(true)
        );
    }
}
