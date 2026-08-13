use serde::{Deserialize, Serialize};

use crate::ElementSummary;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
    Macos,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordinateSpace {
    WindowScreenshot,
    DisplayScreenshot,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureScope {
    Window,
    Display,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ScreenInfo {
    pub coordinate_space: CoordinateSpace,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub window_origin: Option<Point>,
    #[serde(default)]
    pub display_origin: Option<Point>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DisplayRef {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub bounds: Rect,
    pub work_area: Rect,
    pub scale: f64,
    pub topology_generation: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DesktopRegion {
    pub display: DisplayRef,
    pub rect: Rect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DesktopObservation {
    pub session_id: String,
    pub snapshot_id: String,
    pub platform: Platform,
    pub display: DisplayRef,
    pub screen: ScreenInfo,
    pub capture_scope: CaptureScope,
    pub foreground_window: Option<WindowRef>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactRef>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum WindowId {
    String(String),
    Integer(i64),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindowRef {
    pub app: String,
    pub id: WindowId,
    pub title: Option<String>,
    pub pid: Option<u32>,
    #[serde(default)]
    pub bounds: Option<Rect>,
    #[serde(default)]
    pub dpi: Option<u32>,
    #[serde(default)]
    pub visible: Option<bool>,
    #[serde(default)]
    pub minimized: Option<bool>,
    #[serde(default)]
    pub maximized: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AppRef {
    pub id: String,
    pub name: String,
    pub platform: Platform,
    pub is_running: bool,
    pub pid: Option<u32>,
    #[serde(default)]
    pub windows: Vec<WindowRef>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct LaunchResult {
    pub app: AppRef,
    pub started: bool,
    #[serde(default)]
    pub windows: Vec<WindowRef>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Ready,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionInfo {
    pub session_id: String,
    pub platform: Platform,
    pub worker_generation: Option<u64>,
    pub status: SessionStatus,
    pub started_at: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactType {
    Image,
    Tree,
    Jsonl,
    Text,
    File,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ArtifactRef {
    pub id: String,
    pub kind: ArtifactType,
    pub media_type: Option<String>,
    pub path: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub redacted: bool,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Observation {
    pub session_id: String,
    pub snapshot_id: String,
    pub platform: Platform,
    pub window: WindowRef,
    pub screen: Option<ScreenInfo>,
    pub tree: Option<String>,
    #[serde(default)]
    pub elements: Vec<ElementSummary>,
    pub element_count: u64,
    pub raw_node_count: u64,
    pub text_truncated: bool,
    #[serde(default)]
    pub structure_stable: Option<bool>,
    #[serde(default)]
    pub capture_attempts: u32,
    pub capture_scope: CaptureScope,
    #[serde(default)]
    pub capture_failures: Vec<serde_json::Value>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactRef>,
}
