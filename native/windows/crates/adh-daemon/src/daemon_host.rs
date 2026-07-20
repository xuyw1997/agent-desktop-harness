use std::fs;
use std::io;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adh_windows_bindings::{current_session_identity, NamedMutex};

use crate::artifact_store::ArtifactStore;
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
        let session = current_session_identity()?;
        let development = self.config.layout.is_development();
        let _singleton = NamedMutex::acquire(&session.mutex_name(development))
            .map_err(|error| io::Error::new(io::ErrorKind::AlreadyExists, error))?;
        let data_root = DataRoot::initialize(self.config.layout.data_root.clone())?;
        let identity = self.config.manifest.identity();
        let pipe_name = session.pipe_name(development);
        let driver_pipe_name = session.driver_pipe_name(development);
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
        let event_log = EventLogWriter::new(data_root.logs().join("events-stage2.jsonl"));
        let artifacts = ArtifactStore::new(data_root.clone());
        let python_workers = PythonWorkerSupervisor::new(self.config.layout.clone());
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
            shutdown: AtomicBool::new(false),
        });
        pipe_server::serve(state)
    }
}

struct PidFileGuard(std::path::PathBuf);

impl Drop for PidFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
