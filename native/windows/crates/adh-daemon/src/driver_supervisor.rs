use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use adh_protocol::{ErrorInfo, RequestEnvelope, ResponseEnvelope, VersionIdentity};
use adh_windows_bindings::{NamedPipeClient, NamedPipeConnection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{DataRoot, InstallLayout};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverStatus {
    pub adh_version: String,
    pub runtime_id: String,
    pub pid: u32,
    pub pipe_name: String,
    pub ready: bool,
    pub implementation: String,
}

pub struct DriverSupervisor {
    driver_path: PathBuf,
    status_path: PathBuf,
    pipe_name: String,
    data_root: DataRoot,
    identity: VersionIdentity,
    child: Option<Child>,
    next_request_id: AtomicU64,
}

impl DriverSupervisor {
    #[must_use]
    pub fn new(
        layout: &InstallLayout,
        data_root: DataRoot,
        identity: VersionIdentity,
        terminal_session_id: u32,
        pipe_name: String,
    ) -> Self {
        Self {
            driver_path: layout.driver_path(),
            status_path: data_root
                .sessions()
                .join(format!("driver-{terminal_session_id}.json")),
            pipe_name,
            data_root,
            identity,
            child: None,
            next_request_id: AtomicU64::new(1),
        }
    }

    pub(crate) fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    pub fn ensure_running(&mut self, timeout: Duration) -> io::Result<DriverStatus> {
        if let Some(child) = &mut self.child {
            if child.try_wait()?.is_none() {
                let status = self.read_status()?;
                if !status.ready {
                    return Err(io::Error::new(
                        io::ErrorKind::NotConnected,
                        "driver not ready",
                    ));
                }
                return Ok(status);
            }
            self.child = None;
        }
        let _ = fs::remove_file(&self.status_path);
        let stdout = log_file(self.data_root.logs().join("adh-windows-driver.stdout.log"))?;
        let stderr = log_file(self.data_root.logs().join("adh-windows-driver.stderr.log"))?;
        let mut command = Command::new(&self.driver_path);
        command
            .current_dir(self.data_root.root())
            .arg("serve")
            .arg("--status-file")
            .arg(&self.status_path)
            .arg("--pipe-name")
            .arg(&self.pipe_name)
            .arg("--data-root")
            .arg(self.data_root.root())
            .arg("--adh-version")
            .arg(&self.identity.adh_version)
            .arg("--runtime-id")
            .arg(&self.identity.runtime_id)
            .arg("--parent-pid")
            .arg(std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let child = command.spawn()?;
        self.child = Some(child);
        let deadline = Instant::now() + timeout;
        loop {
            let status = if self.status_path.is_file() {
                Some(self.read_status()?)
            } else {
                None
            };
            let child_exit = if let Some(child) = &mut self.child {
                child.try_wait()?
            } else {
                None
            };
            match ready_decision(
                status.as_ref(),
                child_exit.as_ref(),
                Instant::now(),
                deadline,
            ) {
                ReadyDecision::Ready => {
                    let status = status.expect("ready decision requires status");
                    validate_identity(&status, &self.identity)?;
                    return Ok(status);
                }
                ReadyDecision::Exited => {
                    self.child = None;
                    return Err(io::Error::other(format!(
                        "driver exited before ready with {}",
                        child_exit.expect("exit decision requires status")
                    )));
                }
                ReadyDecision::TimedOut => {
                    self.shutdown()?;
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "driver did not report ready before timeout",
                    ));
                }
                ReadyDecision::Continue => {}
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn crash_for_test(&mut self) -> io::Result<()> {
        if let Some(mut child) = self.child.take() {
            child.kill()?;
            let _ = child.wait();
        }
        Ok(())
    }

    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ErrorInfo> {
        let deadline = Instant::now() + timeout;
        let sequence = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("driver_{}_{sequence:08}", std::process::id());
        let request = RequestEnvelope {
            id: id.clone(),
            adh_version: self.identity.adh_version.clone(),
            runtime_id: self.identity.runtime_id.clone(),
            method: method.to_owned(),
            params,
        };
        let payload = serde_json::to_vec(&request).map_err(serialization_failed)?;
        let status = self
            .ensure_running(timeout)
            .map_err(|e| transport_failure(method, &id, None, "start", e))?;
        let pid = Some(status.pid);
        let left = deadline.saturating_duration_since(Instant::now());
        let timeout_ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
        let connection = NamedPipeClient::connect(&self.pipe_name, timeout_ms)
            .map_err(|e| transport_failure(method, &id, pid, "connect", e))?;
        if Instant::now() >= deadline {
            return Err(transport_failure(
                method,
                &id,
                pid,
                "connect",
                io::ErrorKind::TimedOut.into(),
            ));
        }
        let payload = exchange(connection, payload, deadline).map_err(|(phase, e)| {
            let timed_out = e.kind() == io::ErrorKind::TimedOut;
            let mut error = transport_failure(method, &id, pid, phase, e);
            if timed_out {
                // Only terminate our own stalled child. Closing its end of the
                // pipe releases the blocked IO thread. Never replay an action.
                error
                    .details
                    .insert("driver_stopped".into(), self.shutdown().is_ok().into());
            }
            error
        })?;
        let response: ResponseEnvelope = serde_json::from_slice(&payload)
            .map_err(|_| invalid_reply(method, &id, pid, "malformed driver response"))?;
        if response.id != id {
            return Err(invalid_reply(
                method,
                &id,
                pid,
                "driver response correlation id mismatch",
            ));
        }
        let peer = VersionIdentity {
            adh_version: response.adh_version.clone(),
            runtime_id: response.runtime_id.clone(),
        };
        self.identity
            .validate_peer(&peer)
            .map_err(|_| invalid_reply(method, &id, pid, "driver identity mismatch"))?;
        match (response.ok, response.result, response.error) {
            (true, Some(result), None) => Ok(result),
            (false, None, Some(error)) => Err(error),
            _ => Err(invalid_reply(
                method,
                &id,
                pid,
                "inconsistent driver response",
            )),
        }
    }

    pub fn shutdown(&mut self) -> io::Result<()> {
        if let Some(child) = &mut self.child {
            if child.try_wait()?.is_none() {
                child.kill()?;
            }
            child.wait()?;
            self.child = None;
        }
        let _ = fs::remove_file(&self.status_path);
        Ok(())
    }

    fn read_status(&self) -> io::Result<DriverStatus> {
        let bytes = fs::read(&self.status_path)?;
        let status: DriverStatus = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        validate_identity(&status, &self.identity)?;
        if self.pid() != Some(status.pid) || status.pipe_name != self.pipe_name {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "driver PID or pipe name mismatch",
            ));
        }
        Ok(status)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReadyDecision {
    Ready,
    Exited,
    TimedOut,
    Continue,
}

fn ready_decision(
    status: Option<&DriverStatus>,
    child_exit: Option<&std::process::ExitStatus>,
    now: Instant,
    deadline: Instant,
) -> ReadyDecision {
    if child_exit.is_some() {
        ReadyDecision::Exited
    } else if status.is_some_and(|status| status.ready) {
        ReadyDecision::Ready
    } else if now >= deadline {
        ReadyDecision::TimedOut
    } else {
        ReadyDecision::Continue
    }
}

fn validate_identity(status: &DriverStatus, identity: &VersionIdentity) -> io::Result<()> {
    if status.adh_version != identity.adh_version {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "driver adh_version mismatch",
        ));
    }
    if status.runtime_id != identity.runtime_id {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "driver runtime_id mismatch",
        ));
    }
    Ok(())
}

// WaitNamedPipe only limits connection establishment. Bound synchronous
// writes and reads too, using a single deadline and an already connected handle.
fn exchange(
    pipe: NamedPipeConnection,
    payload: Vec<u8>,
    deadline: Instant,
) -> Result<Vec<u8>, (&'static str, io::Error)> {
    let (send, recv) = mpsc::channel();
    thread::Builder::new()
        .name("driver-io".into())
        .spawn(move || {
            if let Err(e) = pipe.write_frame(&payload) {
                let _ = send.send(Err(("write", e)));
                return;
            }
            if send.send(Ok(None)).is_ok() {
                let _ = send.send(
                    pipe.read_frame(MAX_FRAME_BYTES)
                        .map(Some)
                        .map_err(|e| ("read", e)),
                );
            }
        })
        .map_err(|e| ("dispatch", e))?;
    for phase in ["write", "read"] {
        let result = recv
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|err| {
                let kind = match err {
                    mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
                    mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
                };
                (phase, io::Error::new(kind, "driver IO did not complete"))
            })??;
        if let Some(reply) = result {
            return Ok(reply);
        }
    }
    Err(("read", io::Error::other("missing response")))
}

pub(crate) fn read_only(method: &str) -> bool {
    matches!(
        method,
        "computer.list_windows"
            | "computer.list_apps"
            | "computer.list_displays"
            | "computer.get_display"
            | "computer.get_window"
            | "computer.observe"
            | "computer.observe_desktop"
    )
}

fn transport_failure(
    method: &str,
    id: &str,
    pid: Option<u32>,
    phase: &str,
    error: io::Error,
) -> ErrorInfo {
    let unknown = !read_only(method) && matches!(phase, "read" | "write" | "response");
    let transient = matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::TimedOut
    ) || matches!(error.raw_os_error(), Some(109 | 231 | 232 | 233))
        || (phase == "connect" && error.kind() == io::ErrorKind::NotFound);
    ErrorInfo {
        code: "driver_unavailable".into(),
        message: format!("Driver {phase} failed: {error}"),
        recovery: Some(
            if unknown {
                "observe_before_retry"
            } else {
                "restart_driver"
            }
            .into(),
        ),
        retryable: read_only(method) && transient,
        details: [
            ("phase".into(), json!(phase)),
            ("driver_request_id".into(), json!(id)),
            ("driver_pid".into(), json!(pid)),
            ("os_error".into(), json!(error.raw_os_error())),
            ("io_kind".into(), json!(format!("{:?}", error.kind()))),
            ("action_outcome_unknown".into(), json!(unknown)),
        ]
        .into_iter()
        .collect(),
    }
}

fn invalid_reply(method: &str, id: &str, pid: Option<u32>, message: &'static str) -> ErrorInfo {
    let mut error = transport_failure(
        method,
        id,
        pid,
        "response",
        io::Error::new(io::ErrorKind::InvalidData, message),
    );
    error.code = "serialization_failed".into();
    error
}

fn serialization_failed(error: serde_json::Error) -> ErrorInfo {
    ErrorInfo {
        code: "serialization_failed".into(),
        message: error.to_string(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn log_file(path: PathBuf) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use adh_protocol::VersionIdentity;

    use super::{ready_decision, validate_identity, DriverStatus, ReadyDecision};

    #[test]
    fn only_read_only_transport_errors_can_retry() {
        use std::io::ErrorKind;
        let failure = |method: &str, phase: &str| {
            super::transport_failure(method, "req", Some(7), phase, ErrorKind::BrokenPipe.into())
        };
        for phase in ["connect", "write", "read"] {
            assert!(failure("computer.list_windows", phase).retryable);
            for action in ["click", "type_text", "press_key", "launch_app", "unknown"] {
                let err = failure(&format!("computer.{action}"), phase);
                assert!(!err.retryable);
                assert_eq!(err.details["action_outcome_unknown"], phase != "connect");
            }
        }
        let invalid = super::invalid_reply("computer.click", "req", Some(7), "bad response");
        assert_eq!(invalid.details["action_outcome_unknown"], true);
        assert_eq!(invalid.recovery.as_deref(), Some("observe_before_retry"));
        assert!(
            !super::invalid_reply("computer.observe", "req", Some(7), "bad response").retryable
        );
        assert!(
            !super::transport_failure(
                "computer.observe",
                "req",
                None,
                "start",
                ErrorKind::PermissionDenied.into()
            )
            .retryable
        );
    }

    #[test]
    fn version_and_runtime_mismatches_are_rejected() {
        let identity = VersionIdentity {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-a".into(),
        };
        let mut status = DriverStatus {
            adh_version: "0.2.0".into(),
            runtime_id: "runtime-a".into(),
            pid: 1,
            pipe_name: r"\\.\pipe\adh-driver-test".into(),
            ready: true,
            implementation: "rust".into(),
        };
        assert!(validate_identity(&status, &identity).is_err());
        status.adh_version = "0.1.10".into();
        status.runtime_id = "runtime-b".into();
        assert!(validate_identity(&status, &identity).is_err());
    }

    #[test]
    fn missing_ready_status_reaches_timeout_without_false_success() {
        let now = Instant::now();
        assert_eq!(
            ready_decision(None, None, now, now),
            ReadyDecision::TimedOut
        );
        assert_eq!(
            ready_decision(None, None, now, now + Duration::from_secs(1)),
            ReadyDecision::Continue
        );
    }
}
