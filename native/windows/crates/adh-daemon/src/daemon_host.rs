use std::fs;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use adh_windows_bindings::{
    current_session_identity, initialize_per_monitor_dpi_awareness, NamedMutex, NamedPipeClient,
};
use serde_json::json;

use crate::artifact_store::ArtifactStore;
use crate::control_indicator::{ControlIndicator, CONTROL_INDICATOR_IDLE_TIMEOUT};
use crate::driver_supervisor::DriverSupervisor;
use crate::event_log_writer::EventLogWriter;
use crate::pipe_server;
use crate::python_worker_supervisor::PythonWorkerSupervisor;
use crate::request_router::DaemonState;
use crate::session_registry::SessionRegistry;
use crate::snapshot_store::SnapshotStore;
use crate::{DataRoot, InstallLayout, RuntimeManifest};

pub struct DaemonConfig {
    pub layout: InstallLayout,
    pub manifest: RuntimeManifest,
}

impl DaemonConfig {
    pub fn from_current_executable() -> io::Result<Self> {
        let layout = InstallLayout::from_current_executable()?;
        let manifest = RuntimeManifest::load(&layout.manifest_path)?;
        Ok(Self { layout, manifest })
    }
}

pub struct DaemonHost {
    config: DaemonConfig,
}

impl DaemonHost {
    #[must_use]
    pub fn new(config: DaemonConfig) -> Self {
        Self { config }
    }

    pub fn run(self) -> io::Result<()> {
        initialize_per_monitor_dpi_awareness();
        let session = current_session_identity()?;
        let _singleton = NamedMutex::acquire(&session.mutex_name())
            .map_err(|error| io::Error::new(io::ErrorKind::AlreadyExists, error))?;
        let data_root = DataRoot::initialize(self.config.layout.data_root.clone())?;
        let identity = self.config.manifest.identity();
        let pipe_name = session.pipe_name();
        let driver_pipe_name = session.driver_pipe_name();
        let mut driver = DriverSupervisor::new(
            &self.config.layout,
            data_root.clone(),
            identity.clone(),
            session.terminal_session_id,
            driver_pipe_name,
        );
        driver.ensure_running(Duration::from_secs(5))?;
        let pid_path = data_root
            .sessions()
            .join(format!("daemon-{}.pid", session.terminal_session_id));
        fs::write(&pid_path, std::process::id().to_string())?;
        let _pid_guard = PidFileGuard(pid_path);
        let event_log = EventLogWriter::new(data_root.logs().join("events"));
        let artifacts = ArtifactStore::new(data_root.clone());
        let python_workers = PythonWorkerSupervisor::new(self.config.layout.clone());
        let control_indicator = ControlIndicator::new()?;
        let state = Arc::new(DaemonState {
            identity,
            layout: self.config.layout,
            data_root,
            manifest: self.config.manifest,
            session,
            pipe_name,
            driver: Mutex::new(driver),
            sessions: SessionRegistry::new(),
            python_workers,
            artifacts,
            snapshots: SnapshotStore::new(),
            event_log,
            control_indicator,
            shutdown: AtomicBool::new(false),
            admission: Default::default(),
        });
        start_control_indicator_watchdog(&state);
        pipe_server::serve(state)
    }
}

fn start_control_indicator_watchdog(state: &Arc<DaemonState>) {
    let state = Arc::downgrade(state);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(100));
        let Some(state) = state.upgrade() else {
            break;
        };
        if state.shutdown.load(Ordering::Acquire) {
            break;
        }
        if state.control_indicator.stop_requested() {
            state.shutdown.store(true, Ordering::Release);
            let _ = state.event_log.append(&json!({
                "adh_version": state.identity.adh_version,
                "runtime_id": state.identity.runtime_id,
                "event": "control_indicator.user_stop",
                "kind": "control_indicator.user_stop",
                "actor": "user",
                "entry_adapter": "control_overlay",
            }));
            state.python_workers.terminate_all();
            let _ = state.shutdown_driver();
            // Wake the blocking accept so the daemon exits just as with CLI stop.
            let _ = NamedPipeClient::connect(&state.pipe_name, 250);
            break;
        }
        if let Ok(sweep) = state
            .control_indicator
            .sweep_idle(|session_id| state.sessions.is_busy(session_id).unwrap_or(false))
        {
            for session_id in sweep.expired_sessions {
                let _ = state.event_log.append(&json!({
                    "adh_version": state.identity.adh_version,
                    "runtime_id": state.identity.runtime_id,
                    "event": "control_indicator.idle_timeout",
                    "kind": "control_indicator.idle_timeout",
                    "session_id": session_id,
                    "actor": "system",
                    "entry_adapter": "internal",
                    "idle_timeout_ms": CONTROL_INDICATOR_IDLE_TIMEOUT.as_millis(),
                    "session_closed": false,
                }));
            }
        }
    });
}

struct PidFileGuard(std::path::PathBuf);

impl Drop for PidFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
