use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AppRef, ElementSummary, Rect, WindowId, WindowRef};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverWindow {
    pub window: WindowRef,
    pub class_name: String,
    pub executable_path: Option<String>,
    pub bounds: Rect,
    pub dpi: u32,
    pub visible: bool,
    pub minimized: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverListWindowsRequest {
    pub app: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct DriverGetWindowRequest {
    pub window_id: Option<WindowId>,
    pub app: Option<String>,
    pub title_contains: Option<String>,
    pub pid: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverLaunchRequest {
    pub app: Option<String>,
    pub aumid: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    pub wait_for_window_ms: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverLaunchResponse {
    pub app: AppRef,
    pub started: bool,
    #[serde(default)]
    pub windows: Vec<DriverWindow>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverObserveRequest {
    pub window_id: String,
    pub include_screenshot: bool,
    pub include_tree: bool,
    pub screenshot_path: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverTree {
    pub compact_text: String,
    #[serde(default)]
    pub elements: Vec<ElementSummary>,
    pub full_elements: Value,
    pub raw_node_count: u64,
    pub text_truncated: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverCapture {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub media_type: String,
    pub backend: String,
    pub fallback_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverObservation {
    pub window: DriverWindow,
    pub tree: Option<DriverTree>,
    pub capture: Option<DriverCapture>,
}
