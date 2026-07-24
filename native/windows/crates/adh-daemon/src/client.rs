use std::fmt::{Display, Formatter};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};

use adh_protocol::{ErrorInfo, RequestEnvelope, ResponseEnvelope, VersionIdentity};
use adh_windows_bindings::{NamedPipeClient, SessionIdentity};
use serde_json::Value;

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub enum ClientError {
    Io(io::Error),
    Protocol(String),
    Remote(ErrorInfo),
}

impl Display for ClientError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => Display::fmt(error, formatter),
            Self::Protocol(message) => formatter.write_str(message),
            Self::Remote(error) => write!(formatter, "{}: {}", error.code, error.message),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

#[must_use]
pub fn named_pipe_access_was_denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(5)
}

pub struct DaemonClient {
    pipe_name: String,
    identity: VersionIdentity,
    timeout_ms: u32,
}

impl DaemonClient {
    #[must_use]
    pub fn new(session: &SessionIdentity, identity: VersionIdentity, development: bool) -> Self {
        Self {
            pipe_name: session.pipe_name(development),
            identity,
            timeout_ms: 5_000,
        }
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout_ms: u32) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    pub fn request(&self, method: &str, params: Value) -> Result<Value, ClientError> {
        let id = format!(
            "cmd_{}_{}",
            std::process::id(),
            NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
        );
        let request = RequestEnvelope {
            id: id.clone(),
            adh_version: self.identity.adh_version.clone(),
            runtime_id: self.identity.runtime_id.clone(),
            method: method.to_owned(),
            params,
        };
        let payload = serde_json::to_vec(&request)
            .map_err(|error| ClientError::Protocol(error.to_string()))?;
        let connection = NamedPipeClient::connect(&self.pipe_name, self.timeout_ms)?;
        connection.write_frame(&payload)?;
        let response_payload = connection.read_frame(MAX_FRAME_BYTES)?;
        let response: ResponseEnvelope = serde_json::from_slice(&response_payload)
            .map_err(|error| ClientError::Protocol(error.to_string()))?;
        response
            .validate()
            .map_err(|message| ClientError::Protocol(message.to_owned()))?;
        if response.id != id {
            return Err(ClientError::Protocol(format!(
                "response correlation mismatch: expected {id}, got {}",
                response.id
            )));
        }
        let peer = VersionIdentity {
            adh_version: response.adh_version.clone(),
            runtime_id: response.runtime_id.clone(),
        };
        self.identity
            .validate_peer(&peer)
            .map_err(|error| ClientError::Protocol(error.to_string()))?;
        if response.ok {
            Ok(response.result.unwrap_or(Value::Null))
        } else {
            Err(ClientError::Remote(
                response.error.expect("validated error response"),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::named_pipe_access_was_denied;
    use std::io;

    #[test]
    fn classifies_win32_access_denied() {
        assert!(named_pipe_access_was_denied(&io::Error::from_raw_os_error(
            5
        )));
        assert!(named_pipe_access_was_denied(&io::Error::new(
            io::ErrorKind::PermissionDenied,
            "restricted token",
        )));
    }

    #[test]
    fn missing_pipe_is_not_access_denied() {
        assert!(!named_pipe_access_was_denied(&io::Error::new(
            io::ErrorKind::NotFound,
            "pipe not found",
        )));
    }
}
