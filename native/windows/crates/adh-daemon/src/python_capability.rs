use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Mutex;

use adh_protocol::ErrorInfo;
use adh_windows_bindings::secure_random_bytes;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityBinding {
    pub token: String,
    pub session_id: String,
    pub worker_generation: u64,
    pub cell_id: String,
}

#[derive(Default)]
pub struct PythonCapabilityRegistry {
    tokens: Mutex<HashMap<String, CapabilityBinding>>,
}

impl PythonCapabilityRegistry {
    pub fn issue(
        &self,
        session_id: &str,
        worker_generation: u64,
        cell_id: &str,
    ) -> Result<CapabilityBinding, ErrorInfo> {
        let random = secure_random_bytes::<32>().map_err(random_error)?;
        let mut token = String::with_capacity(64);
        for byte in random {
            write!(&mut token, "{byte:02x}").expect("writing to a String cannot fail");
        }
        let binding = CapabilityBinding {
            token: token.clone(),
            session_id: session_id.to_owned(),
            worker_generation,
            cell_id: cell_id.to_owned(),
        };
        self.tokens
            .lock()
            .map_err(lock_error)?
            .insert(token, binding.clone());
        Ok(binding)
    }

    pub fn validate(
        &self,
        token: &str,
        session_id: &str,
        worker_generation: u64,
        cell_id: &str,
    ) -> Result<CapabilityBinding, ErrorInfo> {
        let tokens = self.tokens.lock().map_err(lock_error)?;
        let binding = tokens.get(token).ok_or_else(capability_denied)?;
        if binding.session_id != session_id
            || binding.worker_generation != worker_generation
            || binding.cell_id != cell_id
        {
            return Err(capability_denied());
        }
        Ok(binding.clone())
    }

    pub fn revoke_cell(&self, session_id: &str, generation: u64, cell_id: &str) {
        if let Ok(mut tokens) = self.tokens.lock() {
            tokens.retain(|_, value| {
                value.session_id != session_id
                    || value.worker_generation != generation
                    || value.cell_id != cell_id
            });
        }
    }

    pub fn revoke_session(&self, session_id: &str) {
        if let Ok(mut tokens) = self.tokens.lock() {
            tokens.retain(|_, value| value.session_id != session_id);
        }
    }
}

fn capability_denied() -> ErrorInfo {
    ErrorInfo {
        code: "permission_denied".into(),
        message: "The Python child-call capability is missing, stale, or mis-correlated.".into(),
        recovery: None,
        retryable: false,
        details: Default::default(),
    }
}

fn random_error(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: format!("Failed to issue a secure Python capability: {error}"),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: "The Python capability registry lock is poisoned.".into(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::PythonCapabilityRegistry;

    #[test]
    fn token_is_bound_to_exact_session_generation_and_cell_then_revoked() {
        let registry = PythonCapabilityRegistry::default();
        let binding = registry.issue("session-a", 2, "cell-a").unwrap();
        assert_eq!(binding.token.len(), 64);
        assert!(registry
            .validate(&binding.token, "session-a", 2, "cell-a")
            .is_ok());
        for wrong in [
            ("session-b", 2, "cell-a"),
            ("session-a", 3, "cell-a"),
            ("session-a", 2, "cell-b"),
        ] {
            assert!(registry
                .validate(&binding.token, wrong.0, wrong.1, wrong.2)
                .is_err());
        }
        registry.revoke_cell("session-a", 2, "cell-a");
        assert!(registry
            .validate(&binding.token, "session-a", 2, "cell-a")
            .is_err());
    }
}
