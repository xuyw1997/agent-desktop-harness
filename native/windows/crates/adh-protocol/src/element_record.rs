use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Rect;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ElementRef {
    pub snapshot_id: String,
    pub element_index: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SecondaryAction {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ElementSummary {
    pub element_index: u64,
    #[serde(default)]
    pub parent_index: Option<u64>,
    #[serde(default)]
    pub depth: u32,
    pub role: String,
    pub name: Option<String>,
    pub value: Value,
    #[serde(default)]
    pub automation_id: Option<String>,
    #[serde(default)]
    pub class_name: Option<String>,
    pub bounds: Option<Rect>,
    #[serde(default)]
    pub states: Vec<String>,
    #[serde(default)]
    pub actions: Vec<SecondaryAction>,
}
