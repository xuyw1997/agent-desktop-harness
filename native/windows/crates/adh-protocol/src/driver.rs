use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    AppRef, DisplayRef, ElementSummary, Point, Rect, SecondaryAction, WindowId, WindowRef,
};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverListAppsRequest {}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverListDisplaysRequest {}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverGetDisplayRequest {
    pub display_id: Option<String>,
    pub window_id: Option<String>,
    #[serde(default)]
    pub primary: bool,
}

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
    #[serde(default)]
    pub include_actions: bool,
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
    pub structure_stable: bool,
    pub capture_attempts: u32,
    #[serde(default)]
    pub capture_failures: Vec<Value>,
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
    pub display: DisplayRef,
    pub tree: Option<DriverTree>,
    pub capture: Option<DriverCapture>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverObserveDesktopRequest {
    pub display: DisplayRef,
    pub screenshot_path: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverDesktopObservation {
    pub display: DisplayRef,
    pub capture: DriverCapture,
    pub foreground_window: Option<DriverWindow>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverGlobalKeyRequest {
    pub key: String,
    pub expected_foreground_window_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverDesktopDragRequest {
    pub display: DisplayRef,
    pub start: Point,
    pub end: Point,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverElementTarget {
    pub snapshot_id: String,
    pub element_index: u64,
    pub role: String,
    pub name: Option<String>,
    pub automation_id: Option<String>,
    pub class_name: Option<String>,
    pub bounds: Option<Rect>,
    #[serde(default)]
    pub actions: Vec<SecondaryAction>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DriverAction {
    FocusWindow,
    Click,
    DoubleClick,
    Hover,
    PerformSecondary {
        action: String,
    },
    TypeText {
        text: String,
    },
    SetValue {
        value: String,
    },
    PressKey {
        key: Option<String>,
        keys: Option<Vec<String>>,
    },
    Scroll {
        dx: f64,
        dy: f64,
    },
    Drag {
        start: Point,
        end: Point,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverActionRequest {
    pub window_id: String,
    pub action: DriverAction,
    pub element: Option<DriverElementTarget>,
    pub at: Option<Point>,
    pub point_guard: Option<DriverPointGuard>,
    pub delivery: String,
    pub verify: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverPointGuard {
    pub snapshot_id: String,
    pub window_bounds: Rect,
    pub window_dpi: u32,
    pub screenshot_width: u32,
    pub screenshot_height: u32,
    pub display: DisplayRef,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverRejectedPath {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DriverForegroundResult {
    pub before_window_id: Option<String>,
    pub after_window_id: Option<String>,
    pub changed: bool,
    pub verified: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DriverActionResponse {
    #[serde(default)]
    pub attempted_paths: Vec<String>,
    #[serde(default)]
    pub rejected_paths: Vec<DriverRejectedPath>,
    pub action_path: String,
    pub fallback_used: bool,
    pub relocated: bool,
    pub foreground: Option<DriverForegroundResult>,
    pub verified: bool,
}
