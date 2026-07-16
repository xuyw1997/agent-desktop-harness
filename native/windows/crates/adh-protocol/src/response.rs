use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ErrorInfo;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ResponseEnvelope {
    pub id: String,
    pub adh_version: String,
    pub runtime_id: String,
    pub ok: bool,
    pub result: Option<Value>,
    pub error: Option<ErrorInfo>,
}

impl ResponseEnvelope {
    /// Ensures the success bit and result/error branches cannot contradict each other.
    pub fn validate(&self) -> Result<(), &'static str> {
        match (self.ok, self.result.is_some(), self.error.is_some()) {
            (true, true, false) | (true, false, false) | (false, false, true) => Ok(()),
            _ => Err("response envelope has inconsistent ok/result/error fields"),
        }
    }
}
