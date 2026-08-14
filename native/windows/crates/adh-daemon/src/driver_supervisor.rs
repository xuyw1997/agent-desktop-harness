use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use adh_protocol::{ErrorInfo, RequestEnvelope, ResponseEnvelope, VersionIdentity};
use adh_windows_bindings::NamedPipeClient;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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

    pub fn ensure_running(&mut self, timeout: Duration) -> io::Result<DriverStatus> {
        if let Some(child) = &mut self.child {
            if child.try_wait()?.is_none() {
                return self.read_status();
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
        self.ensure_running(timeout).map_err(driver_unavailable)?;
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
        let timeout_ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        let connection =
            NamedPipeClient::connect(&self.pipe_name, timeout_ms).map_err(driver_unavailable)?;
        connection
            .write_frame(&payload)
            .map_err(driver_unavailable)?;
        let payload = connection
            .read_frame(MAX_FRAME_BYTES)
            .map_err(driver_unavailable)?;
        let response: ResponseEnvelope =
            serde_json::from_slice(&payload).map_err(serialization_failed)?;
        if response.id != id {
            return Err(protocol_error("driver response correlation id mismatch"));
        }
        let peer = VersionIdentity {
            adh_version: response.adh_version.clone(),
            runtime_id: response.runtime_id.clone(),
        };
        self.identity
            .validate_peer(&peer)
            .map_err(|error| protocol_error(&error.to_string()))?;
        if response.ok {
            response
                .result
                .ok_or_else(|| protocol_error("successful driver response omitted result"))
        } else {
            Err(response
                .error
                .unwrap_or_else(|| protocol_error("failed driver response omitted error")))
        }
    }

    pub fn shutdown(&mut self) -> io::Result<()> {
        if let Some(mut child) = self.child.take() {
            if child.try_wait()?.is_none() {
                child.kill()?;
            }
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.status_path);
        Ok(())
    }

    fn read_status(&self) -> io::Result<DriverStatus> {
        let bytes = fs::read(&self.status_path)?;
        let status: DriverStatus = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        validate_identity(&status, &self.identity)?;
        if status.pipe_name != self.pipe_name {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "driver pipe name mismatch",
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
    if status.is_some_and(|status| status.ready) {
        ReadyDecision::Ready
    } else if child_exit.is_some() {
        ReadyDecision::Exited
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

fn driver_unavailable(error: io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "driver_unavailable".into(),
        message: error.to_string(),
        recovery: Some("restart_driver".into()),
        retryable: true,
        details: Default::default(),
    }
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

fn protocol_error(message: &str) -> ErrorInfo {
    ErrorInfo {
        code: "serialization_failed".into(),
        message: message.into(),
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
    fn version_and_runtime_mismatches_are_rejected() {
        let identity = VersionIdentity {
            adh_version: "0.1.5".into(),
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
        status.adh_version = "0.1.5".into();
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
