use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ArtifactRef, ErrorInfo};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryAdapter {
    #[default]
    Cli,
    Mcp,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CellStatus {
    Ok,
    Error,
    Timeout,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseSessionStatus {
    Closed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ResetStatus {
    Reset,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct StartSessionRequest {
    #[serde(default)]
    pub entry_adapter: EntryAdapter,
    #[serde(default)]
    pub set_current: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CloseSessionResult {
    pub session_id: String,
    pub status: CloseSessionStatus,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ResetResult {
    pub session_id: String,
    pub status: ResetStatus,
    pub worker_generation: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CellRequest {
    pub code: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub entry_adapter: EntryAdapter,
}

/// Daemon-issued capability bound to exactly one worker cell.
///
/// This is an internal daemon/worker DTO. Frontend adapters must never mint it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkerCapabilityContext {
    pub session_id: String,
    pub worker_generation: u64,
    pub cell_id: String,
    pub capability_token: String,
}

/// Internal envelope sent by the daemon to the persistent Python worker.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkerCellRequest {
    pub request: CellRequest,
    pub capability: WorkerCapabilityContext,
}

/// Internal worker child call routed back through the daemon while a cell lease is active.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkerChildRequest {
    pub id: String,
    pub session_id: String,
    pub worker_generation: u64,
    pub cell_id: String,
    pub capability_token: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkerChildResult {
    pub id: String,
    pub ok: bool,
    pub result: Value,
    pub error: Option<ErrorInfo>,
    pub event_id: Option<String>,
    pub is_action: bool,
}

const fn default_timeout_ms() -> u64 {
    30_000
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EmitType {
    Text,
    Json,
    Image,
    Artifact,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EmitItem {
    #[serde(rename = "type")]
    pub item_type: EmitType,
    pub value: Value,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CellResult {
    pub adh_version: String,
    pub runtime_id: String,
    pub entry_adapter: EntryAdapter,
    pub session_id: String,
    pub worker_generation: u64,
    pub cell_id: String,
    pub status: CellStatus,
    pub completed_action_count: u64,
    pub has_side_effects: bool,
    pub partial_effects: bool,
    #[serde(default)]
    pub emitted: Vec<EmitItem>,
    #[serde(default)]
    pub emitted_truncated: bool,
    #[serde(default)]
    pub emitted_bytes: u64,
    #[serde(default)]
    pub emitted_original_bytes: u64,
    #[serde(default)]
    pub emitted_dropped_count: u64,
    #[serde(default)]
    pub emitted_duplicate_count: u64,
    #[serde(default)]
    pub emitted_limit_bytes: u64,
    #[serde(default)]
    pub emitted_preview: Option<String>,
    #[serde(default)]
    pub emitted_overflow_artifact_id: Option<String>,
    #[serde(default)]
    pub emitted_overflow_artifact_error: Option<String>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    #[serde(default)]
    pub child_event_ids: Vec<String>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactRef>,
    pub duration_ms: u64,
    pub error: Option<ErrorInfo>,
}
