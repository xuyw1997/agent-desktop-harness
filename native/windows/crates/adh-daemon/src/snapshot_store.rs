use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use adh_protocol::{
    ArtifactRef, DisplayRef, DriverElementTarget, DriverPointGuard, ElementRef, ErrorInfo, Rect,
};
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
    point_geometry: Option<SnapshotPointGeometry>,
    created_at: u64,
    created_at_ms: u64,
    last_accessed_at: u64,
    pin_count: u32,
}

#[derive(Clone, Debug)]
pub struct SnapshotPointGeometry {
    pub window_bounds: Rect,
    pub window_dpi: u32,
    pub screenshot_width: u32,
    pub screenshot_height: u32,
    pub display: DisplayRef,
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

pub struct SnapshotPin<'a> {
    store: &'a SnapshotStore,
    session_id: String,
    snapshot_id: String,
    pub target: DriverElementTarget,
}

pub struct SnapshotPointPin<'a> {
    store: &'a SnapshotStore,
    session_id: String,
    snapshot_id: String,
    pub guard: DriverPointGuard,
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
        self.insert_with_point_geometry(session_id, window_id, full_elements, artifacts, None)
    }

    pub fn insert_with_point_geometry(
        &self,
        session_id: &str,
        window_id: String,
        full_elements: Value,
        artifacts: Vec<ArtifactRef>,
        point_geometry: Option<SnapshotPointGeometry>,
    ) -> Result<(String, Vec<SnapshotEviction>), ErrorInfo> {
        self.insert_at_with_point_geometry(
            session_id,
            window_id,
            full_elements,
            artifacts,
            point_geometry,
            (epoch_seconds(), epoch_millis()),
        )
    }

    #[cfg(test)]
    fn insert_at(
        &self,
        session_id: &str,
        window_id: String,
        full_elements: Value,
        artifacts: Vec<ArtifactRef>,
        now: u64,
    ) -> Result<(String, Vec<SnapshotEviction>), ErrorInfo> {
        self.insert_at_with_point_geometry(
            session_id,
            window_id,
            full_elements,
            artifacts,
            None,
            (now, now.saturating_mul(1000)),
        )
    }

    fn insert_at_with_point_geometry(
        &self,
        session_id: &str,
        window_id: String,
        full_elements: Value,
        artifacts: Vec<ArtifactRef>,
        point_geometry: Option<SnapshotPointGeometry>,
        now: (u64, u64),
    ) -> Result<(String, Vec<SnapshotEviction>), ErrorInfo> {
        let (now_seconds, now_ms) = now;
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let mut evictions = expire_locked(&mut sessions, now_seconds, self.ttl_seconds);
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
                point_geometry,
                created_at: now_seconds,
                created_at_ms: now_ms,
                last_accessed_at: now_seconds,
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

    pub fn pin_element(
        &self,
        session_id: &str,
        window_id: &str,
        element: &ElementRef,
    ) -> Result<SnapshotPin<'_>, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .and_then(|records| records.get_mut(&element.snapshot_id))
            .ok_or_else(|| missing_snapshot(&element.snapshot_id))?;
        if record.window_id != window_id {
            return Err(stale_element(
                element,
                "snapshot belongs to a different window",
            ));
        }
        let value = record
            .full_elements
            .as_array()
            .and_then(|elements| {
                elements.iter().find(|value| {
                    value.get("element_index").and_then(Value::as_u64)
                        == Some(element.element_index)
                })
            })
            .ok_or_else(|| unknown_element_index(element))?;
        let target = DriverElementTarget {
            snapshot_id: element.snapshot_id.clone(),
            element_index: element.element_index,
            role: string_field(value, "role").unwrap_or_else(|| "unknown".into()),
            name: string_field(value, "name"),
            automation_id: string_field(value, "automation_id"),
            class_name: string_field(value, "class_name"),
            bounds: value
                .get("bounds")
                .cloned()
                .filter(|value| !value.is_null())
                .map(serde_json::from_value)
                .transpose()
                .map_err(|error| ErrorInfo {
                    code: "serialization_failed".into(),
                    message: error.to_string(),
                    recovery: Some("restart_daemon".into()),
                    retryable: true,
                    details: Default::default(),
                })?,
            actions: value
                .get("actions")
                .cloned()
                .filter(|value| !value.is_null())
                .map(serde_json::from_value)
                .transpose()
                .map_err(|error| ErrorInfo {
                    code: "serialization_failed".into(),
                    message: error.to_string(),
                    recovery: Some("restart_daemon".into()),
                    retryable: true,
                    details: Default::default(),
                })?
                .unwrap_or_default(),
        };
        record.pin_count = record.pin_count.saturating_add(1);
        record.last_accessed_at = epoch_seconds();
        Ok(SnapshotPin {
            store: self,
            session_id: session_id.to_owned(),
            snapshot_id: element.snapshot_id.clone(),
            target,
        })
    }

    pub fn pin_point(
        &self,
        session_id: &str,
        window_id: &str,
        snapshot_id: &str,
        max_age_ms: u64,
    ) -> Result<SnapshotPointPin<'_>, ErrorInfo> {
        self.pin_point_at(
            session_id,
            window_id,
            snapshot_id,
            max_age_ms,
            epoch_millis(),
        )
    }

    fn pin_point_at(
        &self,
        session_id: &str,
        window_id: &str,
        snapshot_id: &str,
        max_age_ms: u64,
        now_ms: u64,
    ) -> Result<SnapshotPointPin<'_>, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .and_then(|records| records.get_mut(snapshot_id))
            .ok_or_else(|| missing_snapshot(snapshot_id))?;
        if record.window_id != window_id {
            return Err(stale_observation(
                snapshot_id,
                "snapshot_belongs_to_different_window",
            ));
        }
        let age_ms = now_ms.saturating_sub(record.created_at_ms);
        if age_ms > max_age_ms {
            let mut error = stale_observation(snapshot_id, "observation_too_old");
            error.details.insert("age_ms".into(), age_ms.into());
            error.details.insert("max_age_ms".into(), max_age_ms.into());
            return Err(error);
        }
        let geometry = record.point_geometry.clone().ok_or_else(|| {
            stale_observation(snapshot_id, "observation_has_no_window_screenshot")
        })?;
        record.pin_count = record.pin_count.saturating_add(1);
        record.last_accessed_at = epoch_seconds();
        Ok(SnapshotPointPin {
            store: self,
            session_id: session_id.to_owned(),
            snapshot_id: snapshot_id.to_owned(),
            guard: DriverPointGuard {
                snapshot_id: snapshot_id.to_owned(),
                window_bounds: geometry.window_bounds,
                window_dpi: geometry.window_dpi,
                screenshot_width: geometry.screenshot_width,
                screenshot_height: geometry.screenshot_height,
                display: geometry.display,
            },
        })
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

impl Drop for SnapshotPin<'_> {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.store.sessions.lock() {
            if let Some(record) = sessions
                .get_mut(&self.session_id)
                .and_then(|records| records.get_mut(&self.snapshot_id))
            {
                record.pin_count = record.pin_count.saturating_sub(1);
            }
        }
    }
}

impl Drop for SnapshotPointPin<'_> {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.store.sessions.lock() {
            if let Some(record) = sessions
                .get_mut(&self.session_id)
                .and_then(|records| records.get_mut(&self.snapshot_id))
            {
                record.pin_count = record.pin_count.saturating_sub(1);
            }
        }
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

fn missing_snapshot(snapshot_id: &str) -> ErrorInfo {
    ErrorInfo {
        code: "missing_snapshot".into(),
        message: format!("Snapshot {snapshot_id} is unavailable."),
        recovery: Some("observe".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn unknown_element_index(element: &ElementRef) -> ErrorInfo {
    ErrorInfo {
        code: "unknown_element_index".into(),
        message: format!(
            "Snapshot {} does not contain element {}.",
            element.snapshot_id, element.element_index
        ),
        recovery: Some("observe".into()),
        retryable: true,
        details: [
            ("snapshot_id".into(), element.snapshot_id.clone().into()),
            ("element_index".into(), element.element_index.into()),
        ]
        .into_iter()
        .collect(),
    }
}

fn stale_element(element: &ElementRef, reason: &str) -> ErrorInfo {
    ErrorInfo {
        code: "stale_element".into(),
        message: format!(
            "Element {} from snapshot {} is stale.",
            element.element_index, element.snapshot_id
        ),
        recovery: Some("observe".into()),
        retryable: true,
        details: [
            ("snapshot_id".into(), element.snapshot_id.clone().into()),
            ("element_index".into(), element.element_index.into()),
            ("reason".into(), reason.into()),
        ]
        .into_iter()
        .collect(),
    }
}

fn stale_observation(snapshot_id: &str, reason: &str) -> ErrorInfo {
    ErrorInfo {
        code: "stale_observation".into(),
        message: format!("Observation {snapshot_id} is stale for a guarded point action."),
        recovery: Some("observe".into()),
        retryable: true,
        details: [
            ("snapshot_id".into(), snapshot_id.into()),
            ("reason".into(), reason.into()),
        ]
        .into_iter()
        .collect(),
    }
}

fn string_field(value: &Value, name: &str) -> Option<String> {
    value.get(name).and_then(Value::as_str).map(str::to_owned)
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

fn epoch_millis() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use adh_protocol::{DisplayRef, ElementRef, Rect};
    use serde_json::json;

    use super::{
        SnapshotPointGeometry, SnapshotStore, MAX_SNAPSHOTS_PER_SESSION, SNAPSHOT_TTL_SECONDS,
    };

    fn point_geometry() -> SnapshotPointGeometry {
        SnapshotPointGeometry {
            window_bounds: Rect {
                x: 100.0,
                y: 200.0,
                width: 800.0,
                height: 600.0,
            },
            window_dpi: 144,
            screenshot_width: 800,
            screenshot_height: 600,
            display: DisplayRef {
                id: "display:one".into(),
                name: "One".into(),
                primary: true,
                bounds: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1080.0,
                },
                work_area: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1040.0,
                },
                scale: 1.5,
                topology_generation: "topology:one".into(),
            },
        }
    }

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

    #[test]
    fn element_resolution_reports_stable_errors_and_pin_blocks_lru_eviction() {
        let store = SnapshotStore::with_limits(100, 1);
        let elements = json!([{
            "element_index": 7,
            "role": "button",
            "name": "One",
            "automation_id": "num1Button",
            "class_name": "Button",
            "bounds": {"x": 10.0, "y": 20.0, "width": 30.0, "height": 40.0}
        }]);
        let (snapshot, _) = store
            .insert_at("a", "window-a".into(), elements, Vec::new(), 1)
            .unwrap();
        let reference = ElementRef {
            snapshot_id: snapshot.clone(),
            element_index: 7,
        };
        let pin = store.pin_element("a", "window-a", &reference).unwrap();
        assert_eq!(pin.target.automation_id.as_deref(), Some("num1Button"));
        let error = store
            .insert_at("a", "window-a".into(), json!([]), Vec::new(), 2)
            .err()
            .unwrap();
        assert_eq!(error.code, "session_busy");
        drop(pin);
        let (_, evictions) = store
            .insert_at("a", "window-a".into(), json!([]), Vec::new(), 3)
            .unwrap();
        assert_eq!(evictions[0].snapshot_id, snapshot);

        let missing = ElementRef {
            snapshot_id: "missing".into(),
            element_index: 7,
        };
        assert_eq!(
            store
                .pin_element("a", "window-a", &missing)
                .err()
                .unwrap()
                .code,
            "missing_snapshot"
        );
    }

    #[test]
    fn unknown_index_and_wrong_window_are_distinct_from_missing_snapshot() {
        let store = SnapshotStore::new();
        let (snapshot, _) = store
            .insert_at(
                "a",
                "window-a".into(),
                json!([{"element_index": 1, "role": "button"}]),
                Vec::new(),
                1,
            )
            .unwrap();
        let unknown = ElementRef {
            snapshot_id: snapshot.clone(),
            element_index: 2,
        };
        assert_eq!(
            store
                .pin_element("a", "window-a", &unknown)
                .err()
                .unwrap()
                .code,
            "unknown_element_index"
        );
        let stale = ElementRef {
            snapshot_id: snapshot,
            element_index: 1,
        };
        assert_eq!(
            store
                .pin_element("a", "window-b", &stale)
                .err()
                .unwrap()
                .code,
            "stale_element"
        );
    }

    #[test]
    fn guarded_point_pins_fresh_screenshot_geometry_and_rejects_stale_inputs() {
        let store = SnapshotStore::new();
        let (snapshot, _) = store
            .insert_at_with_point_geometry(
                "a",
                "window-a".into(),
                json!([]),
                Vec::new(),
                Some(point_geometry()),
                (1, 1000),
            )
            .unwrap();
        let pin = store
            .pin_point_at("a", "window-a", &snapshot, 500, 1400)
            .unwrap();
        assert_eq!(pin.guard.snapshot_id, snapshot);
        assert_eq!(pin.guard.screenshot_width, 800);
        assert_eq!(pin.guard.display.topology_generation, "topology:one");
        drop(pin);

        let old = store
            .pin_point_at("a", "window-a", &snapshot, 500, 1501)
            .err()
            .unwrap();
        assert_eq!(old.code, "stale_observation");
        assert_eq!(old.details["reason"], "observation_too_old");

        let wrong_window = store
            .pin_point_at("a", "window-b", &snapshot, 500, 1200)
            .err()
            .unwrap();
        assert_eq!(wrong_window.code, "stale_observation");

        let (without_screenshot, _) = store
            .insert_at("b", "window-b".into(), json!([]), Vec::new(), 2)
            .unwrap();
        let missing_capture = store
            .pin_point_at("b", "window-b", &without_screenshot, 500, 2200)
            .err()
            .unwrap();
        assert_eq!(missing_capture.code, "stale_observation");
        assert_eq!(
            missing_capture.details["reason"],
            "observation_has_no_window_screenshot"
        );
    }
}
