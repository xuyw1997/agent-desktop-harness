use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use adh_protocol::{ArtifactRef, ErrorInfo};
use serde_json::Value;

const SNAPSHOT_TTL_SECONDS: u64 = 30 * 60;
const MAX_SNAPSHOTS_PER_SESSION: usize = 128;

#[derive(Clone, Debug)]
pub struct SnapshotRecord {
    pub snapshot_id: String,
    pub session_id: String,
    pub window_id: String,
    pub full_elements: Value,
    pub artifacts: Vec<ArtifactRef>,
    created_at: u64,
    last_accessed_at: u64,
    pin_count: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotEviction {
    pub snapshot_id: String,
    pub session_id: String,
    pub reason: &'static str,
}

pub struct SnapshotStore {
    sessions: Mutex<HashMap<String, HashMap<String, SnapshotRecord>>>,
    next_id: AtomicU64,
    ttl_seconds: u64,
    max_per_session: usize,
}

impl SnapshotStore {
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(SNAPSHOT_TTL_SECONDS, MAX_SNAPSHOTS_PER_SESSION)
    }

    #[must_use]
    fn with_limits(ttl_seconds: u64, max_per_session: usize) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            ttl_seconds,
            max_per_session,
        }
    }

    pub fn insert(
        &self,
        session_id: &str,
        window_id: String,
        full_elements: Value,
        artifacts: Vec<ArtifactRef>,
    ) -> Result<(String, Vec<SnapshotEviction>), ErrorInfo> {
        self.insert_at(
            session_id,
            window_id,
            full_elements,
            artifacts,
            epoch_seconds(),
        )
    }

    fn insert_at(
        &self,
        session_id: &str,
        window_id: String,
        full_elements: Value,
        artifacts: Vec<ArtifactRef>,
        now: u64,
    ) -> Result<(String, Vec<SnapshotEviction>), ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let mut evictions = expire_locked(&mut sessions, now, self.ttl_seconds);
        let session = sessions.entry(session_id.to_owned()).or_default();
        while session.len() >= self.max_per_session {
            let candidate = session
                .values()
                .filter(|record| record.pin_count == 0)
                .min_by_key(|record| (record.last_accessed_at, record.created_at))
                .map(|record| record.snapshot_id.clone())
                .ok_or_else(|| ErrorInfo {
                    code: "session_busy".into(),
                    message: "All snapshots in this session are pinned.".into(),
                    recovery: Some("retry".into()),
                    retryable: true,
                    details: Default::default(),
                })?;
            session.remove(&candidate);
            evictions.push(SnapshotEviction {
                snapshot_id: candidate,
                session_id: session_id.to_owned(),
                reason: "lru",
            });
        }
        let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
        let snapshot_id = format!("snapshot_{}_{sequence:08}", std::process::id());
        session.insert(
            snapshot_id.clone(),
            SnapshotRecord {
                snapshot_id: snapshot_id.clone(),
                session_id: session_id.to_owned(),
                window_id,
                full_elements,
                artifacts,
                created_at: now,
                last_accessed_at: now,
                pin_count: 0,
            },
        );
        Ok((snapshot_id, evictions))
    }

    pub fn clear_session(&self, session_id: &str) -> Result<Vec<SnapshotEviction>, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let mut evictions = sessions
            .remove(session_id)
            .unwrap_or_default()
            .into_values()
            .map(|record| SnapshotEviction {
                snapshot_id: record.snapshot_id,
                session_id: session_id.to_owned(),
                reason: "session_closed",
            })
            .collect::<Vec<_>>();
        evictions.sort_by(|left, right| left.snapshot_id.cmp(&right.snapshot_id));
        Ok(evictions)
    }

    #[cfg(test)]
    fn pin_at(&self, session_id: &str, snapshot_id: &str, now: u64) -> Result<(), ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .and_then(|records| records.get_mut(snapshot_id))
            .ok_or_else(|| missing_snapshot(snapshot_id))?;
        record.pin_count += 1;
        record.last_accessed_at = now;
        Ok(())
    }

    #[cfg(test)]
    fn contains(&self, session_id: &str, snapshot_id: &str) -> bool {
        self.sessions
            .lock()
            .ok()
            .and_then(|sessions| {
                sessions
                    .get(session_id)
                    .map(|records| records.contains_key(snapshot_id))
            })
            .unwrap_or(false)
    }
}

impl Default for SnapshotStore {
    fn default() -> Self {
        Self::new()
    }
}

fn expire_locked(
    sessions: &mut HashMap<String, HashMap<String, SnapshotRecord>>,
    now: u64,
    ttl_seconds: u64,
) -> Vec<SnapshotEviction> {
    let mut evictions = Vec::new();
    for (session_id, records) in sessions.iter_mut() {
        let expired = records
            .values()
            .filter(|record| {
                record.pin_count == 0 && now.saturating_sub(record.created_at) >= ttl_seconds
            })
            .map(|record| record.snapshot_id.clone())
            .collect::<Vec<_>>();
        for snapshot_id in expired {
            records.remove(&snapshot_id);
            evictions.push(SnapshotEviction {
                snapshot_id,
                session_id: session_id.clone(),
                reason: "ttl",
            });
        }
    }
    sessions.retain(|_, records| !records.is_empty());
    evictions.sort_by(|left, right| {
        (&left.session_id, &left.snapshot_id).cmp(&(&right.session_id, &right.snapshot_id))
    });
    evictions
}

#[cfg(test)]
fn missing_snapshot(snapshot_id: &str) -> ErrorInfo {
    ErrorInfo {
        code: "missing_snapshot".into(),
        message: format!("Snapshot {snapshot_id} is unavailable."),
        recovery: Some("observe".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: "The snapshot store lock is poisoned.".into(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{SnapshotStore, MAX_SNAPSHOTS_PER_SESSION, SNAPSHOT_TTL_SECONDS};

    #[test]
    fn production_limits_are_thirty_minutes_and_128_per_session() {
        assert_eq!(SNAPSHOT_TTL_SECONDS, 30 * 60);
        assert_eq!(MAX_SNAPSHOTS_PER_SESSION, 128);
    }

    #[test]
    fn ttl_lru_session_isolation_and_pins_are_independent_of_artifacts() {
        let store = SnapshotStore::with_limits(10, 2);
        let (a1, _) = store
            .insert_at("a", "w".into(), json!([]), Vec::new(), 1)
            .unwrap();
        let (a2, _) = store
            .insert_at("a", "w".into(), json!([]), Vec::new(), 2)
            .unwrap();
        let (b1, _) = store
            .insert_at("b", "w".into(), json!([]), Vec::new(), 2)
            .unwrap();
        store.pin_at("a", &a1, 3).unwrap();
        let (a3, evictions) = store
            .insert_at("a", "w".into(), json!([]), Vec::new(), 4)
            .unwrap();
        assert_eq!(evictions.len(), 1);
        assert_eq!(evictions[0].snapshot_id, a2);
        assert!(store.contains("a", &a1));
        assert!(store.contains("a", &a3));
        assert!(store.contains("b", &b1));

        let (_, evictions) = store
            .insert_at("b", "w".into(), json!([]), Vec::new(), 12)
            .unwrap();
        assert!(evictions
            .iter()
            .any(|eviction| eviction.snapshot_id == b1 && eviction.reason == "ttl"));
        assert!(store.contains("a", &a1));
    }

    #[test]
    fn closing_session_evicts_snapshots_without_touching_artifacts() {
        let store = SnapshotStore::new();
        let (snapshot, _) = store
            .insert_at("a", "w".into(), json!([]), Vec::new(), 1)
            .unwrap();
        let evictions = store.clear_session("a").unwrap();
        assert_eq!(evictions[0].snapshot_id, snapshot);
        assert_eq!(evictions[0].reason, "session_closed");
    }
}
