use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde_json::Value;

pub struct EventLogWriter {
    path: PathBuf,
    write_lock: Mutex<()>,
    next_id: AtomicU64,
}

impl EventLogWriter {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            write_lock: Mutex::new(()),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn append(&self, event: &Value) -> io::Result<()> {
        self.append_with_id(event).map(|_| ())
    }

    pub fn append_with_id(&self, event: &Value) -> io::Result<String> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| io::Error::other("event log lock poisoned"))?;
        let event_id = format!(
            "evt_{}_{}",
            std::process::id(),
            self.next_id.fetch_add(1, Ordering::Relaxed)
        );
        let mut value = event.clone();
        if let Some(object) = value.as_object_mut() {
            object
                .entry("event_id")
                .or_insert_with(|| Value::String(event_id.clone()));
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        serde_json::to_writer(&mut file, &value).map_err(io::Error::other)?;
        file.write_all(b"\n")?;
        file.flush()?;
        file.sync_data()?;
        Ok(event_id)
    }
}
