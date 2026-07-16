use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use adh_protocol::{
    CloseSessionResult, CloseSessionStatus, ErrorInfo, LeaseOwner, Platform, SessionInfo,
    SessionLeaseResult, SessionStatus,
};

struct SessionRecord {
    info: SessionInfo,
    lease: Option<SessionLeaseResult>,
}

pub struct SessionRegistry {
    sessions: Mutex<HashMap<String, SessionRecord>>,
    next_id: AtomicU64,
}

impl Default for SessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn create(&self) -> Result<SessionInfo, ErrorInfo> {
        let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("session_{}_{sequence:08}", std::process::id());
        let info = SessionInfo {
            session_id: session_id.clone(),
            platform: Platform::Windows,
            worker_generation: None,
            status: SessionStatus::Ready,
            started_at: rfc3339_now(),
        };
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        sessions.insert(
            session_id,
            SessionRecord {
                info: info.clone(),
                lease: None,
            },
        );
        Ok(info)
    }

    pub fn attach(&self, session_id: &str) -> Result<SessionInfo, ErrorInfo> {
        let sessions = self.sessions.lock().map_err(lock_error)?;
        sessions
            .get(session_id)
            .map(|record| record.info.clone())
            .ok_or_else(|| session_not_found(session_id))
    }

    pub fn close(&self, session_id: &str) -> Result<CloseSessionResult, ErrorInfo> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let record = sessions
            .get(session_id)
            .ok_or_else(|| session_not_found(session_id))?;
        if record.lease.is_some() {
            return Err(session_busy(session_id));
        }
        sessions.remove(session_id);
        Ok(CloseSessionResult {
            session_id: session_id.to_owned(),
            status: CloseSessionStatus::Closed,
        })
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
        if record.lease.is_some() {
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
            _ => Err(ErrorInfo {
                code: "invalid_argument".into(),
                message: "The session lease does not match the active lease.".into(),
                recovery: None,
                retryable: false,
                details: [("session_id".into(), session_id.into())]
                    .into_iter()
                    .collect(),
            }),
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
    use adh_protocol::LeaseOwner;

    use super::SessionRegistry;

    #[test]
    fn lease_is_immediate_and_never_queues() {
        let registry = SessionRegistry::new();
        let session = registry.create().unwrap();
        let lease = registry
            .acquire(&session.session_id, LeaseOwner::Sdk)
            .unwrap();
        let busy = registry
            .acquire(&session.session_id, LeaseOwner::Robot)
            .unwrap_err();
        assert_eq!(busy.code, "session_busy");
        assert!(registry.close(&session.session_id).is_err());
        registry
            .release(&session.session_id, &lease.lease_id)
            .unwrap();
        registry.close(&session.session_id).unwrap();
    }

    #[test]
    fn daemon_restart_forgets_old_sessions() {
        let first_generation = SessionRegistry::new();
        let session = first_generation.create().unwrap();
        let second_generation = SessionRegistry::new();
        assert_eq!(
            second_generation
                .attach(&session.session_id)
                .unwrap_err()
                .code,
            "session_not_found"
        );
    }
}
