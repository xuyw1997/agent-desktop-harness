use std::io;

use crate::{sys, OwnedHandle};

pub struct NamedPipeServer {
    handle: OwnedHandle,
}

pub struct NamedPipeConnection {
    handle: OwnedHandle,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedPipeClientIdentity {
    pub process_id: u32,
    pub user_sid: String,
    pub terminal_session_id: u32,
}

pub struct NamedPipeClient;

impl NamedPipeServer {
    pub fn create(pipe_name: &str, allowed_user_sid: &str) -> io::Result<Self> {
        Ok(Self {
            handle: sys::create_named_pipe(pipe_name, allowed_user_sid)?,
        })
    }

    pub fn accept(self) -> io::Result<NamedPipeConnection> {
        sys::connect_named_pipe(&self.handle)?;
        Ok(NamedPipeConnection {
            handle: self.handle,
        })
    }
}

impl NamedPipeClient {
    pub fn connect(pipe_name: &str, timeout_ms: u32) -> io::Result<NamedPipeConnection> {
        Ok(NamedPipeConnection {
            handle: sys::open_named_pipe(pipe_name, timeout_ms)?,
        })
    }
}

impl NamedPipeConnection {
    pub fn client_identity(&self) -> io::Result<NamedPipeClientIdentity> {
        sys::named_pipe_client_identity(&self.handle)
    }

    pub fn read_frame(&self, maximum_bytes: usize) -> io::Result<Vec<u8>> {
        let mut header = [0_u8; 4];
        sys::read_exact(&self.handle, &mut header)?;
        let size = u32::from_be_bytes(header) as usize;
        if size > maximum_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "named-pipe frame exceeds configured maximum",
            ));
        }
        let mut payload = vec![0_u8; size];
        sys::read_exact(&self.handle, &mut payload)?;
        Ok(payload)
    }

    pub fn write_frame(&self, payload: &[u8]) -> io::Result<()> {
        let size = u32::try_from(payload.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame is too large"))?;
        sys::write_all(&self.handle, &size.to_be_bytes())?;
        sys::write_all(&self.handle, payload)
    }
}

#[cfg(test)]
mod tests {
    use super::NamedPipeClientIdentity;
    use crate::{sys, SessionIdentity};

    #[test]
    fn pipe_acl_is_current_user_only_and_protected() {
        let sddl = sys::user_only_pipe_sddl("S-1-5-21-100");
        assert_eq!(sddl, "D:P(A;;GA;;;S-1-5-21-100)");
        assert!(!sddl.contains("BA"));
        assert!(!sddl.contains("WD"));
    }

    #[test]
    fn caller_must_match_both_sid_and_terminal_session() {
        let server = SessionIdentity {
            user_sid: "S-1-5-21-100".into(),
            terminal_session_id: 1,
            window_station: "WinSta0".into(),
            desktop: "Default".into(),
            interactive: true,
            rdp: false,
        };
        let exact = NamedPipeClientIdentity {
            process_id: 10,
            user_sid: server.user_sid.clone(),
            terminal_session_id: 1,
        };
        let other_user = NamedPipeClientIdentity {
            user_sid: "S-1-5-21-200".into(),
            ..exact.clone()
        };
        let other_session = NamedPipeClientIdentity {
            terminal_session_id: 2,
            ..exact.clone()
        };
        assert!(caller_matches_session(&server, &exact));
        assert!(!caller_matches_session(&server, &other_user));
        assert!(!caller_matches_session(&server, &other_session));
    }

    fn caller_matches_session(server: &SessionIdentity, caller: &NamedPipeClientIdentity) -> bool {
        caller.user_sid == server.user_sid
            && caller.terminal_session_id == server.terminal_session_id
    }
}
