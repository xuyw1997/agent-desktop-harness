use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Platform;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IssueSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorMode {
    Dev,
    Release,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallChannel {
    WindowsZip,
    WindowsNpm,
    WindowsInstaller,
    MacosApp,
    HomebrewCask,
    MacosNpm,
    Dev,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DoctorIssue {
    pub code: String,
    pub severity: IssueSeverity,
    pub message: String,
    pub recovery: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InstallIdentity {
    pub install_channel: InstallChannel,
    pub install_root: String,
    pub runtime_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DoctorReport {
    pub adh_version: String,
    pub platform: Platform,
    pub mode: DoctorMode,
    pub ready: bool,
    #[serde(default)]
    pub issues: Vec<DoctorIssue>,
    pub next_action: Option<String>,
    pub install: InstallIdentity,
    #[serde(default)]
    pub platform_details: BTreeMap<String, Value>,
}

impl DoctorReport {
    pub fn validate(&self) -> Result<(), &'static str> {
        let has_error = self
            .issues
            .iter()
            .any(|issue| issue.severity == IssueSeverity::Error);
        if self.ready && has_error {
            return Err("ready DoctorReport cannot contain an error issue");
        }
        if !self.ready && !has_error {
            return Err("unready DoctorReport must contain an error issue");
        }
        Ok(())
    }
}
