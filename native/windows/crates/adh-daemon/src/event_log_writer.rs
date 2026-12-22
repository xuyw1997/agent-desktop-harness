use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

pub struct EventLogWriter {
    root: PathBuf,
    write_lock: Mutex<()>,
    next_id: AtomicU64,
}

impl EventLogWriter {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            write_lock: Mutex::new(()),
            next_id: AtomicU64::new(1),
        }
    }

    // Bound runtime diagnostics independently from the existing audit stream.
    // Each terminal session has one daemon and its own pair of files.
    pub(crate) fn health(&self, terminal: u32, event: &Value) -> io::Result<()> {
        const LIMIT: u64 = 1024 * 1024;
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| io::Error::other("event log lock poisoned"))?;
        fs::create_dir_all(&self.root)?;
        let path = self.root.join(format!("health-{terminal}.jsonl"));
        let mut value = event.clone();
        value["timestamp"] = Value::String(rfc3339_utc(SystemTime::now()));
        let mut bytes = serde_json::to_vec(&value).map_err(io::Error::other)?;
        bytes.push(b'\n');
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "diagnostic too large",
            ));
        }
        if fs::metadata(&path).is_ok_and(|meta| meta.len() + bytes.len() as u64 > LIMIT) {
            fs::rename(&path, path.with_extension("previous.jsonl"))?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(&bytes)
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
        let now = SystemTime::now();
        let mut value = event.clone();
        if let Some(object) = value.as_object_mut() {
            object
                .entry("event_id")
                .or_insert_with(|| Value::String(event_id.clone()));
            object
                .entry("timestamp")
                .or_insert_with(|| Value::String(rfc3339_utc(now)));
            if !object.contains_key("kind") {
                if let Some(kind) = object.get("event").cloned() {
                    object.insert("kind".into(), kind);
                }
            }
        }
        let path = self.partition_path(now);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        serde_json::to_writer(&mut file, &value).map_err(io::Error::other)?;
        file.write_all(b"\n")?;
        file.flush()?;
        file.sync_data()?;
        Ok(event_id)
    }

    fn partition_path(&self, now: SystemTime) -> PathBuf {
        let days = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 86_400;
        let (year, month, day) = civil_date_from_unix_days(days as i64);
        self.root
            .join(format!("{year:04}"))
            .join(format!("{month:02}"))
            .join(format!("{day:02}"))
            .join(format!("events-{year:04}{month:02}{day:02}.jsonl"))
    }
}

fn rfc3339_utc(now: SystemTime) -> String {
    let elapsed = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs();
    let days = (seconds / 86_400) as i64;
    let time = seconds % 86_400;
    let (year, month, day) = civil_date_from_unix_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        time / 3_600,
        (time % 3_600) / 60,
        time % 60,
        elapsed.subsec_millis(),
    )
}

// Howard Hinnant's civil-from-days algorithm. The input is a UTC day offset
// from 1970-01-01, so partitioning is deterministic and independent of the
// machine's local timezone or daylight-saving rules.
fn civil_date_from_unix_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use super::{civil_date_from_unix_days, rfc3339_utc, EventLogWriter};

    #[test]
    fn health_log_keeps_one_previous_file_per_terminal() {
        let root = std::env::temp_dir().join(format!("adh-health-{}", std::process::id()));
        let writer = EventLogWriter::new(root.clone());
        for sequence in 0..3 {
            writer
                .health(
                    7,
                    &serde_json::json!({"seq":sequence,"data":"x".repeat(550_000)}),
                )
                .unwrap();
        }
        let seq = |name: &str| {
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(root.join(name)).unwrap()).unwrap();
            value["seq"].as_u64().unwrap()
        };
        assert_eq!(seq("health-7.previous.jsonl"), 1);
        assert_eq!(seq("health-7.jsonl"), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn utc_day_partition_uses_calendar_directories() {
        assert_eq!(civil_date_from_unix_days(0), (1970, 1, 1));
        assert_eq!(civil_date_from_unix_days(20_304), (2025, 8, 4));

        let writer = EventLogWriter::new(PathBuf::from("events"));
        assert_eq!(
            writer.partition_path(UNIX_EPOCH + Duration::from_secs(20_304 * 86_400)),
            PathBuf::from("events/2025/08/04/events-20250804.jsonl")
        );
        assert_eq!(
            rfc3339_utc(UNIX_EPOCH + Duration::from_millis(1_234)),
            "1970-01-01T00:00:01.234Z"
        );
    }
}
