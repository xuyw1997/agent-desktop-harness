use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use adh_protocol::{CellResult, WorkerCellRequest};
use adh_windows_bindings::{
    secure_random_bytes, NamedPipeClient, NamedPipeConnection, NamedPipeServer, ProcessJob,
};

use crate::InstallLayout;

struct WorkerProcess {
    generation: u64,
    child: Mutex<Child>,
    control: Mutex<NamedPipeConnection>,
    _job: Mutex<ProcessJob>,
}

pub struct PythonWorkerSupervisor {
    layout: InstallLayout,
    workers: Mutex<HashMap<String, Arc<WorkerProcess>>>,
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
        user_sid: &str,
        daemon_pipe: &str,
    ) -> io::Result<u32> {
        if generation == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "worker generation must be non-zero",
            ));
        }
        if self
            .workers
            .lock()
            .map_err(lock_error)?
            .contains_key(session_id)
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the session already owns a Python worker",
            ));
        }

        let control_pipe = private_worker_pipe_name()?;
        let server = NamedPipeServer::create(&control_pipe, user_sid)?;
        let log_root = self.layout.data_root.join("logs");
        std::fs::create_dir_all(&log_root)?;
        let log_path = log_root.join(format!("python-worker-{session_id}.log"));
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        let mut child = Command::new(self.layout.python_worker_path())
            .env("ADH_WORKER_SESSION_ID", session_id)
            .env("ADH_WORKER_GENERATION", generation.to_string())
            .env("ADH_CONTROL_PIPE", &control_pipe)
            .env("ADH_DAEMON_PIPE", daemon_pipe)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()?;
        let job = ProcessJob::kill_on_close()?;
        if let Err(error) = job.assign(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        let pid = child.id();
        let connection = match accept_worker_connection(
            server,
            &control_pipe,
            &mut child,
            Duration::from_secs(10),
            &log_path,
        ) {
            Ok(connection) => connection,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        self.workers.lock().map_err(lock_error)?.insert(
            session_id.to_owned(),
            Arc::new(WorkerProcess {
                generation,
                child: Mutex::new(child),
                control: Mutex::new(connection),
                _job: Mutex::new(job),
            }),
        );
        Ok(pid)
    }

    pub fn execute(
        &self,
        session_id: &str,
        request: &WorkerCellRequest,
        timeout: Duration,
    ) -> io::Result<CellResult> {
        let worker = self.worker(session_id)?;
        if worker.generation != request.capability.worker_generation {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "worker generation does not match the cell capability",
            ));
        }
        let payload = serde_json::to_vec(request).map_err(io::Error::other)?;
        let timed_out = Arc::new(AtomicBool::new(false));
        let timer_worker = Arc::clone(&worker);
        let timer_timed_out = Arc::clone(&timed_out);
        let (cancel_tx, cancel_rx) = mpsc::channel();
        let timer = thread::spawn(move || {
            if cancel_rx.recv_timeout(timeout).is_err() {
                timer_timed_out.store(true, Ordering::Release);
                if let Ok(mut child) = timer_worker.child.lock() {
                    let _ = child.kill();
                }
            }
        });

        let response = (|| {
            let control = worker.control.lock().map_err(lock_error)?;
            control.write_frame(&payload)?;
            let payload = control.read_frame(16 * 1024 * 1024)?;
            serde_json::from_slice::<CellResult>(&payload).map_err(io::Error::other)
        })();
        let _ = cancel_tx.send(());
        let _ = timer.join();
        if timed_out.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Python cell exceeded its timeout",
            ));
        }
        response
    }

    pub(crate) fn is_empty(&self) -> io::Result<bool> {
        Ok(self.workers.lock().map_err(lock_error)?.is_empty())
    }

    pub fn generation(&self, session_id: &str) -> io::Result<Option<u64>> {
        Ok(self
            .workers
            .lock()
            .map_err(lock_error)?
            .get(session_id)
            .map(|worker| worker.generation))
    }

    pub fn pid(&self, session_id: &str) -> io::Result<Option<u32>> {
        let worker = self
            .workers
            .lock()
            .map_err(lock_error)?
            .get(session_id)
            .cloned();
        worker
            .map(|worker| {
                worker
                    .child
                    .lock()
                    .map_err(lock_error)
                    .map(|child| child.id())
            })
            .transpose()
    }

    pub fn terminate(&self, session_id: &str) -> io::Result<bool> {
        let worker = self.workers.lock().map_err(lock_error)?.remove(session_id);
        let Some(worker) = worker else {
            return Ok(false);
        };
        let mut child = worker.child.lock().map_err(lock_error)?;
        let _ = child.kill();
        let _ = child.wait();
        Ok(true)
    }

    pub fn terminate_all(&self) {
        let workers = if let Ok(mut workers) = self.workers.lock() {
            workers
                .drain()
                .map(|(_, worker)| worker)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        for worker in workers {
            if let Ok(mut child) = worker.child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn worker(&self, session_id: &str) -> io::Result<Arc<WorkerProcess>> {
        self.workers
            .lock()
            .map_err(lock_error)?
            .get(session_id)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "session worker is not running"))
    }
}

fn accept_worker_connection(
    server: NamedPipeServer,
    pipe_name: &str,
    child: &mut Child,
    timeout: Duration,
    log_path: &std::path::Path,
) -> io::Result<NamedPipeConnection> {
    let (sender, receiver) = mpsc::channel();
    let accept_thread = thread::spawn(move || {
        let _ = sender.send(server.accept());
    });
    let started = Instant::now();
    loop {
        match receiver.try_recv() {
            Ok(result) => {
                let _ = accept_thread.join();
                return result;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                let _ = accept_thread.join();
                return Err(io::Error::other("worker control accept thread stopped"));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if let Some(status) = child.try_wait()? {
            wake_accept(pipe_name);
            let _ = accept_thread.join();
            return Err(io::Error::other(format!(
                "Python worker exited during control handshake with {status}; see {}",
                log_path.display()
            )));
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            wake_accept(pipe_name);
            let _ = accept_thread.join();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "Python worker did not connect its control pipe within {} ms; see {}",
                    timeout.as_millis(),
                    log_path.display()
                ),
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn wake_accept(pipe_name: &str) {
    let _ = NamedPipeClient::connect(pipe_name, 250);
}

impl Drop for PythonWorkerSupervisor {
    fn drop(&mut self) {
        self.terminate_all();
    }
}

fn private_worker_pipe_name() -> io::Result<String> {
    let random = secure_random_bytes::<24>()?;
    let mut token = String::with_capacity(48);
    for byte in random {
        write!(&mut token, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(format!(r"\\.\pipe\adh-worker-{token}"))
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> io::Error {
    io::Error::other("the Python worker supervisor lock is poisoned")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::InstallLayout;

    use super::PythonWorkerSupervisor;

    fn layout() -> InstallLayout {
        InstallLayout {
            install_root: PathBuf::from(r"C:\Programs\ADH\payload"),
            data_root: PathBuf::from(r"C:\ADH Data"),
            manifest_path: PathBuf::from(r"C:\Programs\ADH\payload\runtime-manifest.json"),
        }
    }

    #[test]
    fn missing_worker_is_reported_without_spawning() {
        let supervisor = PythonWorkerSupervisor::new(layout());
        assert_eq!(supervisor.generation("session-a").unwrap(), None);
        assert_eq!(supervisor.pid("session-a").unwrap(), None);
        assert!(!supervisor.terminate("session-a").unwrap());
    }
}
