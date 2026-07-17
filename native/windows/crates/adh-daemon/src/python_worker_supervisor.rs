use std::collections::HashMap;
use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use adh_windows_bindings::ProcessJob;

use crate::InstallLayout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkerControlHandles {
    pub read: usize,
    pub write: usize,
}

struct WorkerProcess {
    generation: u64,
    child: Child,
    _job: ProcessJob,
}

pub struct PythonWorkerSupervisor {
    layout: InstallLayout,
    workers: Mutex<HashMap<String, WorkerProcess>>,
}

impl PythonWorkerSupervisor {
    #[must_use]
    pub fn new(layout: InstallLayout) -> Self {
        Self {
            layout,
            workers: Mutex::new(HashMap::new()),
        }
    }

    pub fn spawn(
        &self,
        session_id: &str,
        generation: u64,
        control: WorkerControlHandles,
    ) -> io::Result<u32> {
        if generation == 0 || control.read == 0 || control.write == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "worker generation and inherited control handles must be non-zero",
            ));
        }
        let mut workers = self.workers.lock().map_err(lock_error)?;
        if workers.contains_key(session_id) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the session already owns a Python worker",
            ));
        }
        let mut child = Command::new(self.layout.python_worker_path())
            .env("ADH_WORKER_SESSION_ID", session_id)
            .env("ADH_WORKER_GENERATION", generation.to_string())
            .env("ADH_CONTROL_READ_HANDLE", control.read.to_string())
            .env("ADH_CONTROL_WRITE_HANDLE", control.write.to_string())
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()?;
        let job = ProcessJob::kill_on_close()?;
        if let Err(error) = job.assign(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        let pid = child.id();
        workers.insert(
            session_id.to_owned(),
            WorkerProcess {
                generation,
                child,
                _job: job,
            },
        );
        Ok(pid)
    }

    pub fn generation(&self, session_id: &str) -> io::Result<Option<u64>> {
        Ok(self
            .workers
            .lock()
            .map_err(lock_error)?
            .get(session_id)
            .map(|worker| worker.generation))
    }

    pub fn terminate(&self, session_id: &str) -> io::Result<bool> {
        let worker = self.workers.lock().map_err(lock_error)?.remove(session_id);
        let Some(mut worker) = worker else {
            return Ok(false);
        };
        let _ = worker.child.kill();
        worker.child.wait()?;
        Ok(true)
    }

    pub fn terminate_all(&self) {
        if let Ok(mut workers) = self.workers.lock() {
            for (_, mut worker) in workers.drain() {
                let _ = worker.child.kill();
                let _ = worker.child.wait();
            }
        }
    }
}

impl Drop for PythonWorkerSupervisor {
    fn drop(&mut self) {
        self.terminate_all();
    }
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> io::Error {
    io::Error::other("the Python worker supervisor lock is poisoned")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::InstallLayout;

    use super::{PythonWorkerSupervisor, WorkerControlHandles};

    fn layout() -> InstallLayout {
        InstallLayout {
            install_root: PathBuf::from(r"C:\ADH Dev"),
            data_root: PathBuf::from(r"C:\ADH Data"),
            manifest_path: PathBuf::from(r"C:\ADH Dev\runtime-manifest.dev.json"),
        }
    }

    #[test]
    fn invalid_or_duplicate_control_ownership_is_rejected_before_spawn() {
        let supervisor = PythonWorkerSupervisor::new(layout());
        assert!(supervisor
            .spawn("session-a", 0, WorkerControlHandles { read: 1, write: 2 })
            .is_err());
        assert!(supervisor
            .spawn("session-a", 1, WorkerControlHandles { read: 0, write: 2 })
            .is_err());
        assert_eq!(supervisor.generation("session-a").unwrap(), None);
        assert!(!supervisor.terminate("session-a").unwrap());
    }
}
