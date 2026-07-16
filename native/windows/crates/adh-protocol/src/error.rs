use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Stable machine-readable error returned by every ADH adapter.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ErrorInfo {
    pub code: String,
    pub message: String,
    pub recovery: Option<String>,
    pub retryable: bool,
    #[serde(default)]
    pub details: BTreeMap<String, Value>,
}
