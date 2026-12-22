use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use adh_protocol::{
    CloseSessionResult, CloseSessionStatus, EntryAdapter, ErrorInfo, LeaseOwner, Platform,
    ResetResult, ResetStatus, SessionInfo, SessionLeaseResult, SessionStatus,
};

use crate::python_capability::{CapabilityBinding, PythonCapabilityRegistry};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PythonCellLease {
    pub session_id: String,
    pub worker_generation: u64,
    pub cell_id: String,
    pub capability: CapabilityBinding,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PythonCellProgress {
    pub completed_action_count: u64,
    pub child_event_ids: Vec<String>,
    pub start_event_id: Option<String>,
    pub entry_adapter: Option<EntryAdapter>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PythonCellEventContext {
    pub cell_id: String,
    pub start_event_id: Option<String>,
    pub entry_adapter: Option<EntryAdapter>,
}

struct SessionRecord {
    info: SessionInfo,
    lease: Option<SessionLeaseResult>,
    active_cell: Option<PythonCellLease>,
    active_cell_progress: PythonCellProgress,
    worker_pid: Option<u32>,
}

pub struct PythonSessionRegistry {
    sessions: Mutex<HashMap<String, SessionRecord>>,
    current_cli_session: Mutex<Option<String>>,
    capabilities: PythonCapabilityRegistry,
    next_id: AtomicU64,
}

impl Default for PythonSessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PythonSessionRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            current_cli_session: Mutex::new(None),
            capabilities: PythonCapabilityRegistry::default(),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn create(&self) -> Result<SessionInfo, ErrorInfo> {
        let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("session_{}_{sequence:08}", std::process::id());
        let info = SessionInfo {
            session_id: session_id.clone(),
            platform: Platform::Windows,
            worker_generation: Some(1),
            status: SessionStatus::Ready,
            started_at: rfc3339_now(),
        };
        self.sessions.lock().map_err(lock_error)?.insert(
            session_id,
            SessionRecord {
                info: info.clone(),
                lease: None,
                active_cell: None,
                active_cell_progress: PythonCellProgress::default(),
                worker_pid: None,
            },
        );
        Ok(info)
    }

    pub fn attach(&self, session_id: &str) -> Result<SessionInfo, ErrorInfo> {
        self.sessions
            .lock()
            .map_err(lock_error)?
            .get(session_id)
            .map(|record| record.info.clone())
            .ok_or_else(|| session_not_found(session_id))
    }

    pub fn list(&self) -> Result<Vec<SessionInfo>, ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        let mut values = sessions
            .values()
            .map(|record| record.info.clone())
            .collect::<Vec<_>>();
        values.sort_by(|left, right| left.session_id.cmp(&right.session_id));
        Ok(values)
    }

    /// Include waiting sessions: the next cell still needs its Python globals.
    pub fn counts(&self) -> Result<(usize, usize), ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        let busy = sessions
            .values()
            .filter(|s| s.lease.is_some() || s.active_cell.is_some())
            .count();
        Ok((sessions.len(), busy))
    }

    pub fn is_busy(&self, session_id: &str) -> Result<bool, ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        Ok(record.lease.is_some() || record.active_cell.is_some())
    }

    pub fn current_cli(&self) -> Result<Option<SessionInfo>, ErrorInfo> {
        let current = self.current_cli_session.lock().map_err(lock_error)?.clone();
        let Some(session_id) = current else {
            return Ok(None);
        };
        match self.attach(&session_id) {
            Ok(info) => Ok(Some(info)),
            Err(error) if error.code == "session_not_found" => {
                *self.current_cli_session.lock().map_err(lock_error)? = None;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub fn use_as_current_cli(&self, session_id: &str) -> Result<SessionInfo, ErrorInfo> {
        let info = self.attach(session_id)?;
        *self.current_cli_session.lock().map_err(lock_error)? = Some(session_id.to_owned());
        Ok(info)
    }

    pub fn close(&self, session_id: &str) -> Result<CloseSessionResult, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        if record.lease.is_some() || record.active_cell.is_some() {
            return Err(session_busy(session_id));
        }
        sessions.remove(session_id);
        drop(sessions);
        let mut current = self.current_cli_session.lock().map_err(lock_error)?;
        if current.as_deref() == Some(session_id) {
            *current = None;
        }
        drop(current);
        self.capabilities.revoke_session(session_id);
        Ok(CloseSessionResult {
            session_id: session_id.to_owned(),
            status: CloseSessionStatus::Closed,
        })
    }

    pub fn reset(&self, session_id: &str) -> Result<ResetResult, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        if record.lease.is_some() || record.active_cell.is_some() {
            return Err(session_busy(session_id));
        }
        let generation = record.info.worker_generation.unwrap_or(0) + 1;
        record.info.worker_generation = Some(generation);
        record.worker_pid = None;
        drop(sessions);
        self.capabilities.revoke_session(session_id);
        Ok(ResetResult {
            session_id: session_id.to_owned(),
            status: ResetStatus::Reset,
            worker_generation: generation,
        })
    }

    pub fn bind_worker(&self, session_id: &str, pid: u32) -> Result<u64, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        record.worker_pid = Some(pid);
        Ok(record.info.worker_generation.unwrap_or(1))
    }

    pub fn worker_pid(&self, session_id: &str) -> Result<Option<u32>, ErrorInfo> {
        self.sessions
            .lock()
            .map_err(lock_error)?
            .get(session_id)
            .map(|record| record.worker_pid)
            .ok_or_else(|| session_not_found(session_id))
    }

    pub fn begin_cell(&self, session_id: &str) -> Result<PythonCellLease, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        if record.lease.is_some() || record.active_cell.is_some() {
            return Err(session_busy(session_id));
        }
        let generation = record.info.worker_generation.unwrap_or(1);
        let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cell_id = format!("cell_{}_{generation}_{sequence:08}", std::process::id());
        let capability = self.capabilities.issue(session_id, generation, &cell_id)?;
        let lease = PythonCellLease {
            session_id: session_id.to_owned(),
            worker_generation: generation,
            cell_id,
            capability,
        };
        record.active_cell = Some(lease.clone());
        record.active_cell_progress = PythonCellProgress::default();
        Ok(lease)
    }

    pub fn record_child(
        &self,
        session_id: &str,
        generation: u64,
        cell_id: &str,
        event_id: String,
        completed_action: bool,
    ) -> Result<(), ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        let active = record.active_cell.as_ref().ok_or_else(capability_denied)?;
        if active.worker_generation != generation || active.cell_id != cell_id {
            return Err(capability_denied());
        }
        record.active_cell_progress.child_event_ids.push(event_id);
        if completed_action {
            record.active_cell_progress.completed_action_count += 1;
        }
        Ok(())
    }

    pub fn record_cell_start(
        &self,
        lease: &PythonCellLease,
        event_id: String,
        entry_adapter: EntryAdapter,
    ) -> Result<(), ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(&lease.session_id)
            .ok_or_else(|| session_not_found(&lease.session_id))?;
        match &record.active_cell {
            Some(active) if active == lease => {
                record.active_cell_progress.start_event_id = Some(event_id);
                record.active_cell_progress.entry_adapter = Some(entry_adapter);
                Ok(())
            }
            _ => Err(capability_denied()),
        }
    }

    pub fn active_cell_event_context(
        &self,
        session_id: &str,
    ) -> Result<Option<PythonCellEventContext>, ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        Ok(record
            .active_cell
            .as_ref()
            .map(|active| PythonCellEventContext {
                cell_id: active.cell_id.clone(),
                start_event_id: record.active_cell_progress.start_event_id.clone(),
                entry_adapter: record.active_cell_progress.entry_adapter,
            }))
    }

    pub fn cell_progress(&self, lease: &PythonCellLease) -> Result<PythonCellProgress, ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get(&lease.session_id)
            .ok_or_else(|| session_not_found(&lease.session_id))?;
        match &record.active_cell {
            Some(active) if active == lease => Ok(record.active_cell_progress.clone()),
            _ => Err(capability_denied()),
        }
    }

    pub fn validate_child(
        &self,
        token: &str,
        session_id: &str,
        generation: u64,
        cell_id: &str,
    ) -> Result<(), ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        let active = record.active_cell.as_ref().ok_or_else(capability_denied)?;
        if active.worker_generation != generation || active.cell_id != cell_id {
            return Err(capability_denied());
        }
        drop(sessions);
        self.capabilities
            .validate(token, session_id, generation, cell_id)
            .map(|_| ())
    }

    pub fn finish_cell(&self, lease: &PythonCellLease) -> Result<(), ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(&lease.session_id)
            .ok_or_else(|| session_not_found(&lease.session_id))?;
        match &record.active_cell {
            Some(active) if active == lease => record.active_cell = None,
            _ => return Err(capability_denied()),
        }
        record.active_cell_progress = PythonCellProgress::default();
        drop(sessions);
        self.capabilities
            .revoke_cell(&lease.session_id, lease.worker_generation, &lease.cell_id);
        Ok(())
    }

    pub fn worker_exited(&self, session_id: &str, pid: u32) -> Result<u64, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        if record.worker_pid != Some(pid) {
            return Err(capability_denied());
        }
        record.worker_pid = None;
        record.active_cell = None;
        record.active_cell_progress = PythonCellProgress::default();
        let generation = record.info.worker_generation.unwrap_or(1) + 1;
        record.info.worker_generation = Some(generation);
        drop(sessions);
        self.capabilities.revoke_session(session_id);
        Ok(generation)
    }

    pub fn acquire(
        &self,
        session_id: &str,
        owner: LeaseOwner,
    ) -> Result<SessionLeaseResult, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        if record.lease.is_some() || record.active_cell.is_some() {
            return Err(session_busy(session_id));
        }
        let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
        let lease = SessionLeaseResult {
            session_id: session_id.to_owned(),
            lease_id: format!("lease_{}_{sequence:08}", std::process::id()),
            owner,
        };
        record.lease = Some(lease.clone());
        Ok(lease)
    }

    pub fn release(&self, session_id: &str, lease_id: &str) -> Result<(), ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        match &record.lease {
            Some(lease) if lease.lease_id == lease_id => {
                record.lease = None;
                Ok(())
            }
            _ => Err(invalid_lease(session_id)),
        }
    }
}

fn session_not_found(session_id: &str) -> ErrorInfo {
    ErrorInfo {
        code: "session_not_found".into(),
        message: format!("Session {session_id} does not exist in this daemon generation."),
        recovery: Some("start_session".into()),
        retryable: false,
        details: [("session_id".into(), session_id.into())]
            .into_iter()
            .collect(),
    }
}

fn session_busy(session_id: &str) -> ErrorInfo {
    ErrorInfo {
        code: "session_busy".into(),
        message: format!("Session {session_id} already has an active top-level execution lease."),
        recovery: Some("retry".into()),
        retryable: true,
        details: [("session_id".into(), session_id.into())]
            .into_iter()
            .collect(),
    }
}

fn invalid_lease(session_id: &str) -> ErrorInfo {
    ErrorInfo {
        code: "invalid_argument".into(),
        message: "The session lease does not match the active lease.".into(),
        recovery: None,
        retryable: false,
        details: [("session_id".into(), session_id.into())]
            .into_iter()
            .collect(),
    }
}

fn capability_denied() -> ErrorInfo {
    ErrorInfo {
        code: "permission_denied".into(),
        message: "The Python capability is not valid for the active cell.".into(),
        recovery: None,
        retryable: false,
        details: Default::default(),
    }
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: "The daemon session registry lock is poisoned.".into(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn rfc3339_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (seconds / 86_400) as i64;
    let time = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3_600,
        (time % 3_600) / 60,
        time % 60
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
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
    use adh_protocol::{EntryAdapter, LeaseOwner};

    use super::PythonSessionRegistry;

    #[test]
    fn one_cell_per_session_never_queues_and_child_requires_exact_capability() {
        let registry = PythonSessionRegistry::new();
        let session = registry.create().unwrap();
        assert_eq!(session.worker_generation, Some(1));
        let cell = registry.begin_cell(&session.session_id).unwrap();
        assert_eq!(
            registry.begin_cell(&session.session_id).unwrap_err().code,
            "session_busy"
        );
        assert!(registry
            .validate_child(
                &cell.capability.token,
                &session.session_id,
                cell.worker_generation,
                &cell.cell_id,
            )
            .is_ok());
        assert!(registry
            .validate_child(
                &cell.capability.token,
                &session.session_id,
                cell.worker_generation + 1,
                &cell.cell_id,
            )
            .is_err());
        registry.finish_cell(&cell).unwrap();
        assert!(registry
            .validate_child(
                &cell.capability.token,
                &session.session_id,
                cell.worker_generation,
                &cell.cell_id,
            )
            .is_err());
    }

    #[test]
    fn reset_and_worker_exit_advance_generation_and_revoke() {
        let registry = PythonSessionRegistry::new();
        let session = registry.create().unwrap();
        let reset = registry.reset(&session.session_id).unwrap();
        assert_eq!(reset.worker_generation, 2);
        registry.bind_worker(&session.session_id, 123).unwrap();
        let cell = registry.begin_cell(&session.session_id).unwrap();
        assert_eq!(
            registry
                .worker_exited(&session.session_id, 999)
                .unwrap_err()
                .code,
            "permission_denied"
        );
        assert_eq!(registry.worker_exited(&session.session_id, 123).unwrap(), 3);
        assert!(registry
            .validate_child(
                &cell.capability.token,
                &session.session_id,
                cell.worker_generation,
                &cell.cell_id,
            )
            .is_err());
    }

    #[test]
    fn daemon_tracks_completed_child_actions_until_cell_finishes() {
        let registry = PythonSessionRegistry::new();
        let session = registry.create().unwrap();
        let cell = registry.begin_cell(&session.session_id).unwrap();
        registry
            .record_child(
                &session.session_id,
                cell.worker_generation,
                &cell.cell_id,
                "event_1".into(),
                false,
            )
            .unwrap();
        registry
            .record_child(
                &session.session_id,
                cell.worker_generation,
                &cell.cell_id,
                "event_2".into(),
                true,
            )
            .unwrap();
        let progress = registry.cell_progress(&cell).unwrap();
        assert_eq!(progress.completed_action_count, 1);
        assert_eq!(progress.child_event_ids, ["event_1", "event_2"]);
        registry.finish_cell(&cell).unwrap();
        assert!(registry.cell_progress(&cell).is_err());
    }

    #[test]
    fn active_cell_exposes_only_canonical_event_correlation() {
        let registry = PythonSessionRegistry::new();
        let session = registry.create().unwrap();
        let cell = registry.begin_cell(&session.session_id).unwrap();
        registry
            .record_cell_start(&cell, "cell-start-event".into(), EntryAdapter::Mcp)
            .unwrap();

        let context = registry
            .active_cell_event_context(&session.session_id)
            .unwrap()
            .unwrap();
        assert_eq!(context.cell_id, cell.cell_id);
        assert_eq!(context.start_event_id.as_deref(), Some("cell-start-event"));
        assert_eq!(context.entry_adapter, Some(EntryAdapter::Mcp));

        registry.finish_cell(&cell).unwrap();
        assert!(registry
            .active_cell_event_context(&session.session_id)
            .unwrap()
            .is_none());
    }

    #[test]
    fn sdk_lease_remains_immediate_and_close_refuses_busy_session() {
        let registry = PythonSessionRegistry::new();
        let session = registry.create().unwrap();
        let lease = registry
            .acquire(&session.session_id, LeaseOwner::Sdk)
            .unwrap();
        assert_eq!(
            registry
                .acquire(&session.session_id, LeaseOwner::Robot)
                .unwrap_err()
                .code,
            "session_busy"
        );
        assert!(registry.close(&session.session_id).is_err());
        registry
            .release(&session.session_id, &lease.lease_id)
            .unwrap();
        registry.close(&session.session_id).unwrap();
    }
}
