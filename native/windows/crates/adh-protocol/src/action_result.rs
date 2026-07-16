use serde::{Deserialize, Serialize};

use crate::ErrorInfo;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ActionResult {
    pub ok: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct VerificationResult {
    pub ok: bool,
    pub matched: bool,
    pub attempts: u32,
    pub last_snapshot_id: Option<String>,
    pub duration_ms: u64,
    pub error: Option<ErrorInfo>,
}
