use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::{Duration, Instant};

use adh_protocol::{
    AppRef, DriverAction, DriverActionRequest, DriverActionResponse, DriverCapture,
    DriverElementTarget, DriverForegroundResult, DriverGetWindowRequest, DriverLaunchRequest,
    DriverLaunchResponse, DriverListWindowsRequest, DriverObservation, DriverObserveRequest,
    DriverRejectedPath, DriverTree, DriverWindow, ElementSummary, ErrorInfo, Platform, Point, Rect,
    RequestEnvelope, ResponseEnvelope, SecondaryAction, WindowId, WindowRef,
};
use adh_windows_bindings::{
    activate_application, capture_window_to_bmp, current_process_security,
    current_session_identity, ensure_foreground, enumerate_windows,
    initialize_per_monitor_dpi_awareness, input_desktop_available, install_crash_handler,
    perform_uia_action, process_is_running, process_security, read_control_tree, resolve_window,
    send_key_tokens, send_mouse_click, send_mouse_double_click, send_mouse_drag, send_text_input,
    send_wheel_input, ForegroundState, NamedPipeServer, UiActionError, UiActionKind,
    UiActionTarget, WindowInfo,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Serialize)]
struct DriverStatus<'a> {
    adh_version: &'a str,
    runtime_id: &'a str,
    pid: u32,
    pipe_name: &'a str,
    ready: bool,
    implementation: &'static str,
}

struct DriverState {
    adh_version: String,
    runtime_id: String,
}

fn main() -> ExitCode {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--identity")) {
        return match static_identity() {
            Ok(value) => {
                println!("{value}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("adh-windows-driver: {error}");
                ExitCode::FAILURE
            }
        };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("adh-windows-driver: {error}");
            ExitCode::FAILURE
        }
    }
}

fn static_identity() -> io::Result<Value> {
    let executable = fs::canonicalize(std::env::current_exe()?)?;
    let root = executable
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "driver has no parent"))?;
    let path = root.join("runtime-manifest.json");
    let bytes = fs::read(&path)?;
    let manifest: Value = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(json!({
        "adh_version": manifest.get("adh_version").and_then(Value::as_str),
        "runtime_id": manifest.get("runtime_id").and_then(Value::as_str)
    }))
}

fn run() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let command = arguments.next().unwrap_or_else(|| "help".into());
    let options = parse_options(arguments)?;
    if command != "serve" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected the serve command",
        ));
    }
    initialize_per_monitor_dpi_awareness();
    let data_root = required_path(&options, "--data-root")?;
    install_crash_handler("adh-windows-driver", &data_root.join("crash"));
    let status_path = required_path(&options, "--status-file")?;
    let pipe_name = required(&options, "--pipe-name")?.to_owned();
    let adh_version = required(&options, "--adh-version")?.to_owned();
    let runtime_id = required(&options, "--runtime-id")?.to_owned();
    let parent_pid = required(&options, "--parent-pid")?
        .parse::<u32>()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let session = current_session_identity()?;
    if pipe_name != session.driver_pipe_name(true) && pipe_name != session.driver_pipe_name(false) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "driver pipe name does not match the current user and terminal session",
        ));
    }
    write_status(
        &status_path,
        &DriverStatus {
            adh_version: &adh_version,
            runtime_id: &runtime_id,
            pid: std::process::id(),
            pipe_name: &pipe_name,
            ready: true,
            implementation: "rust",
        },
    )?;
    monitor_parent(parent_pid, status_path);
    let state = DriverState {
        adh_version,
        runtime_id,
    };
    loop {
        let server = NamedPipeServer::create(&pipe_name, &session.user_sid)?;
        let connection = server.accept()?;
        let caller = connection.client_identity()?;
        if caller.user_sid != session.user_sid
            || caller.terminal_session_id != session.terminal_session_id
        {
            continue;
        }
        let payload = match connection.read_frame(MAX_FRAME_BYTES) {
            Ok(payload) => payload,
            Err(_) => continue,
        };
        let response = match serde_json::from_slice::<RequestEnvelope>(&payload) {
            Ok(request) => route(&state, request),
            Err(error) => ResponseEnvelope {
                id: "malformed".into(),
                adh_version: state.adh_version.clone(),
                runtime_id: state.runtime_id.clone(),
                ok: false,
                result: None,
                error: Some(driver_error(
                    "invalid_argument",
                    error.to_string(),
                    None,
                    false,
                )),
            },
        };
        let payload = serde_json::to_vec(&response).map_err(io::Error::other)?;
        connection.write_frame(&payload)?;
    }
}

fn route(state: &DriverState, request: RequestEnvelope) -> ResponseEnvelope {
    let result = if request.adh_version != state.adh_version {
        Err(driver_error(
            "version_mismatch",
            "driver and daemon ADH versions differ",
            Some("reinstall"),
            false,
        ))
    } else if request.runtime_id != state.runtime_id {
        Err(driver_error(
            "runtime_identity_mismatch",
            "driver and daemon runtime identities differ",
            Some("reinstall"),
            false,
        ))
    } else {
        match request.method.as_str() {
            "driver.status" => Ok(json!({
                "adh_version": state.adh_version,
                "runtime_id": state.runtime_id,
                "pid": std::process::id(),
                "ready": true,
                "implementation": "rust"
            })),
            "computer.list_windows" => decode::<DriverListWindowsRequest>(&request.params)
                .and_then(list_windows)
                .and_then(to_value),
            "computer.get_window" => decode::<DriverGetWindowRequest>(&request.params)
                .and_then(get_window)
                .and_then(to_value),
            "computer.launch_app" => decode::<DriverLaunchRequest>(&request.params)
                .and_then(launch_app)
                .and_then(to_value),
            "computer.observe" => decode::<DriverObserveRequest>(&request.params)
                .and_then(observe)
                .and_then(to_value),
            "computer.focus_window"
            | "computer.click"
            | "computer.double_click"
            | "computer.perform_secondary"
            | "computer.type_text"
            | "computer.set_value"
            | "computer.press_key"
            | "computer.scroll"
            | "computer.drag" => decode::<DriverActionRequest>(&request.params)
                .and_then(dispatch_action)
                .and_then(to_value),
            _ => Err(driver_error(
                "invalid_argument",
                format!("unknown driver method {}", request.method),
                None,
                false,
            )),
        }
    };
    let (ok, result, error) = match result {
        Ok(value) => (true, Some(value), None),
        Err(error) => (false, None, Some(error)),
    };
    ResponseEnvelope {
        id: request.id,
        adh_version: state.adh_version.clone(),
        runtime_id: state.runtime_id.clone(),
        ok,
        result,
        error,
    }
}

fn list_windows(request: DriverListWindowsRequest) -> Result<Vec<DriverWindow>, ErrorInfo> {
    let mut windows = enumerate_windows()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?;
    if let Some(app) = request.app {
        windows.retain(|window| app_matches(window, &app));
    }
    Ok(windows.into_iter().map(driver_window).collect())
}

fn get_window(request: DriverGetWindowRequest) -> Result<DriverWindow, ErrorInfo> {
    let mut windows = enumerate_windows()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?;
    if let Some(window_id) = request.window_id {
        let id = match window_id {
            WindowId::String(value) => value,
            WindowId::Integer(_) => {
                return Err(driver_error(
                    "window_not_found",
                    "integer window ids are not valid Windows opaque ids",
                    Some("list_windows"),
                    true,
                ));
            }
        };
        windows.retain(|window| window.id == id);
    } else {
        if let Some(app) = request.app {
            windows.retain(|window| app_matches(window, &app));
        }
        if let Some(title) = request.title_contains {
            let title = title.to_lowercase();
            windows.retain(|window| window.title.to_lowercase().contains(&title));
        }
        if let Some(pid) = request.pid {
            windows.retain(|window| window.process_id == pid);
        }
    }
    unique_window(windows)
}

fn launch_app(request: DriverLaunchRequest) -> Result<DriverLaunchResponse, ErrorInfo> {
    if request.app.is_some() == request.aumid.is_some() {
        return Err(driver_error(
            "invalid_argument",
            "exactly one of app or aumid is required",
            None,
            false,
        ));
    }
    if let Some(app) = request.app {
        let existing = list_windows(DriverListWindowsRequest {
            app: Some(app.clone()),
        })?;
        if request.args.is_empty() && !existing.is_empty() {
            let pid = existing.first().and_then(|window| window.window.pid);
            return Ok(launch_response(app, false, pid, existing));
        }
        let existing_ids = existing
            .iter()
            .filter_map(|window| match &window.window.id {
                WindowId::String(id) => Some(id.clone()),
                WindowId::Integer(_) => None,
            })
            .collect::<HashSet<_>>();
        let child = Command::new(&app)
            .args(&request.args)
            .spawn()
            .map_err(|error| platform_error("launch_failed", error, "check_app_identity"))?;
        let pid = child.id();
        let windows = wait_for_windows(request.wait_for_window_ms, |window| {
            window.process_id == pid
                || (app_matches(window, &app) && !existing_ids.contains(&window.id))
        })?;
        Ok(launch_response(app, true, Some(pid), windows))
    } else {
        let aumid = request.aumid.expect("exclusive identity checked");
        let pid = activate_application(&aumid, &request.args)
            .map_err(|error| platform_error("launch_failed", error, "check_aumid"))?;
        let windows = wait_for_windows(request.wait_for_window_ms, |window| {
            window.process_id == pid
        })?;
        Ok(launch_response(aumid, true, Some(pid), windows))
    }
}

fn observe(request: DriverObserveRequest) -> Result<DriverObservation, ErrorInfo> {
    let window = resolve_window(&request.window_id)
        .map_err(|error| platform_error("window_not_found", error, "get_window"))?;
    let driver_window = driver_window(window.clone());
    let tree = if request.include_tree {
        let hwnd = window.hwnd().ok_or_else(|| {
            driver_error(
                "window_not_found",
                "invalid Windows opaque window id",
                Some("get_window"),
                true,
            )
        })?;
        let tree = read_control_tree(hwnd, window.bounds, request.include_actions)
            .map_err(|error| platform_error("observation_failed", error, "observe"))?;
        let elements = tree
            .elements
            .iter()
            .map(|element| ElementSummary {
                element_index: element.index,
                role: element.role.clone(),
                name: element.name.clone(),
                value: element.value.clone().map_or(Value::Null, Value::String),
                bounds: element.bounds.map(|bounds| Rect {
                    x: bounds.x,
                    y: bounds.y,
                    width: bounds.width,
                    height: bounds.height,
                }),
                states: [
                    element.enabled.then_some("enabled".to_owned()),
                    element.visible.then_some("visible".to_owned()),
                    element
                        .keyboard_focusable
                        .then_some("keyboard_focusable".to_owned()),
                    element.focused.then_some("focused".to_owned()),
                ]
                .into_iter()
                .flatten()
                .collect(),
                actions: element
                    .actions
                    .iter()
                    .map(|action| SecondaryAction {
                        id: action.id.clone(),
                        label: action.label.clone(),
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        let full_elements = tree
            .elements
            .iter()
            .map(|element| {
                json!({
                    "element_index": element.index,
                    "parent_index": element.parent_index,
                    "depth": element.depth,
                    "role": element.role,
                    "name": element.name,
                    "value": element.value,
                    "automation_id": element.automation_id,
                    "class_name": element.class_name,
                    "bounds": element.bounds.map(|bounds| json!({
                        "x": bounds.x, "y": bounds.y,
                        "width": bounds.width, "height": bounds.height
                    })),
                    "enabled": element.enabled,
                    "visible": element.visible,
                    "keyboard_focusable": element.keyboard_focusable,
                    "focused": element.focused,
                    "actions": element.actions.iter().map(|action| json!({
                        "id": action.id,
                        "label": action.label
                    })).collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        Some(DriverTree {
            compact_text: tree.compact_text,
            elements,
            full_elements: Value::Array(full_elements),
            raw_node_count: tree.raw_node_count,
            text_truncated: tree.text_truncated,
            structure_stable: tree.structure_stable,
            capture_attempts: tree.capture_attempts,
        })
    } else {
        None
    };
    let capture = if request.include_screenshot {
        let path = request.screenshot_path.ok_or_else(|| {
            driver_error(
                "invalid_argument",
                "screenshot_path is required when include_screenshot is true",
                None,
                false,
            )
        })?;
        let result = capture_window_to_bmp(&request.window_id, Path::new(&path))
            .map_err(|error| platform_error("capture_unavailable", error, "observe_tree_only"))?;
        Some(DriverCapture {
            path,
            width: result.width,
            height: result.height,
            media_type: result.media_type.into(),
            backend: result.backend.into(),
            fallback_reason: result.fallback_reason,
        })
    } else {
        None
    };
    Ok(DriverObservation {
        window: driver_window,
        tree,
        capture,
    })
}

fn dispatch_action(request: DriverActionRequest) -> Result<DriverActionResponse, ErrorInfo> {
    if !matches!(request.delivery.as_str(), "auto" | "foreground") {
        return Err(driver_error(
            "background_unavailable",
            "Windows first usable supports auto and foreground delivery only.",
            None,
            false,
        ));
    }
    if !matches!(request.verify.as_str(), "auto" | "none") {
        return Err(driver_error(
            "platform_not_supported",
            "Windows first usable supports auto and none verification only.",
            None,
            false,
        ));
    }
    let window = resolve_window(&request.window_id)
        .map_err(|error| platform_error("window_not_found", error, "get_window"))?;
    policy_gate(&window)?;
    let hwnd = window.hwnd().ok_or_else(|| {
        driver_error(
            "window_not_found",
            "invalid Windows opaque window id",
            Some("get_window"),
            true,
        )
    })?;
    let mut attempted_paths = Vec::new();
    let mut rejected_paths = Vec::new();
    let mut relocated = false;
    let mut live_bounds = None;

    if matches!(&request.action, DriverAction::FocusWindow) {
        let path = "windows.win32.set_foreground";
        attempted_paths.push(path.into());
        let foreground = ensure_foreground(hwnd).map_err(|error| {
            action_error(
                "foreground_swap_failed",
                &error.to_string(),
                "get_window",
                &attempted_paths,
                &rejected_paths,
            )
        })?;
        return Ok(DriverActionResponse {
            attempted_paths,
            rejected_paths,
            action_path: path.into(),
            fallback_used: false,
            relocated: false,
            foreground: Some(foreground_result(foreground)),
            verified: true,
        });
    }

    let semantic_only = matches!(
        &request.action,
        DriverAction::SetValue { .. } | DriverAction::PerformSecondary { .. }
    );
    let semantic_foreground = if semantic_only && request.delivery == "foreground" {
        attempted_paths.push("windows.win32.set_foreground".into());
        Some(ensure_foreground(hwnd).map_err(|error| {
            action_error(
                "foreground_swap_failed",
                &error.to_string(),
                "get_window",
                &attempted_paths,
                &rejected_paths,
            )
        })?)
    } else {
        None
    };

    if request.delivery == "auto" || semantic_only {
        if let (Some(element), Some((path, action))) = (
            request.element.as_ref(),
            semantic_action(&request.action, request.verify == "auto"),
        ) {
            attempted_paths.push(path.to_owned());
            let target = ui_target(element);
            match perform_uia_action(hwnd, window.bounds, &target, &action) {
                Ok(result) => {
                    relocated = result.relocated;
                    live_bounds = result.bounds;
                    if result.applied {
                        return Ok(DriverActionResponse {
                            attempted_paths,
                            rejected_paths,
                            action_path: path.into(),
                            fallback_used: false,
                            relocated,
                            foreground: semantic_foreground.map(foreground_result),
                            verified: result.verified,
                        });
                    }
                    let reason = result
                        .rejection_reason
                        .unwrap_or_else(|| "unsupported_pattern".into());
                    if reason == "verification_failed" {
                        return Err(action_error(
                            "verification_failed",
                            "The semantic action effect could not be verified.",
                            "observe",
                            &attempted_paths,
                            &rejected_paths,
                        ));
                    }
                    rejected_paths.push(DriverRejectedPath {
                        path: path.into(),
                        reason,
                    });
                    if semantic_only {
                        return Err(unsupported_semantic_action(
                            &request.action,
                            &attempted_paths,
                            &rejected_paths,
                        ));
                    }
                }
                Err(UiActionError::Stale | UiActionError::Ambiguous) => {
                    return Err(stale_driver_element(element));
                }
                Err(UiActionError::Failed(error)) => {
                    rejected_paths.push(DriverRejectedPath {
                        path: path.into(),
                        reason: format!("dispatch_error: {error}"),
                    });
                    if semantic_only {
                        return Err(unsupported_semantic_action(
                            &request.action,
                            &attempted_paths,
                            &rejected_paths,
                        ));
                    }
                }
            }
        }
    }

    if semantic_only {
        return Err(unsupported_semantic_action(
            &request.action,
            &attempted_paths,
            &rejected_paths,
        ));
    }

    let path = foreground_path(&request.action);
    attempted_paths.push(path.into());
    let foreground = ensure_foreground(hwnd).map_err(|error| {
        action_error(
            "foreground_swap_failed",
            &error.to_string(),
            "get_window",
            &attempted_paths,
            &rejected_paths,
        )
    })?;
    let point = action_point(&request, &window, live_bounds);
    let dispatch = match &request.action {
        DriverAction::Click => {
            let point = point.ok_or_else(|| {
                driver_error(
                    "stale_element",
                    "The click target has no usable bounds.",
                    Some("observe"),
                    true,
                )
            })?;
            send_mouse_click(point.0, point.1)
        }
        DriverAction::DoubleClick => {
            let point = point.ok_or_else(|| {
                driver_error(
                    "stale_element",
                    "The double-click target has no usable bounds.",
                    Some("observe"),
                    true,
                )
            })?;
            send_mouse_double_click(point.0, point.1)
        }
        DriverAction::TypeText { text } => {
            if request.element.is_some() {
                let point = point.ok_or_else(|| {
                    driver_error(
                        "stale_element",
                        "The text target has no usable bounds.",
                        Some("observe"),
                        true,
                    )
                })?;
                send_mouse_click(point.0, point.1).and_then(|()| send_text_input(text))
            } else {
                send_text_input(text)
            }
        }
        DriverAction::PressKey { key, keys } => {
            let tokens = key
                .iter()
                .cloned()
                .chain(keys.iter().flatten().cloned())
                .collect::<Vec<_>>();
            send_key_tokens(&tokens)
        }
        DriverAction::Scroll { dx, dy } => {
            let point = point.expect("scroll always has a window-center fallback");
            send_wheel_input(point.0, point.1, *dx, *dy)
        }
        DriverAction::Drag { start, end } => {
            send_mouse_drag(window_point(&window, start), window_point(&window, end))
        }
        DriverAction::FocusWindow
        | DriverAction::PerformSecondary { .. }
        | DriverAction::SetValue { .. } => unreachable!("handled before foreground dispatch"),
    };
    dispatch.map_err(|error| {
        action_error(
            "action_failed",
            &error.to_string(),
            "observe",
            &attempted_paths,
            &rejected_paths,
        )
    })?;
    let fallback_used = !rejected_paths.is_empty();
    Ok(DriverActionResponse {
        attempted_paths,
        rejected_paths,
        action_path: path.into(),
        fallback_used,
        relocated,
        foreground: Some(foreground_result(foreground)),
        verified: true,
    })
}

fn semantic_action(action: &DriverAction, verify: bool) -> Option<(&'static str, UiActionKind)> {
    match action {
        DriverAction::Click => Some(("windows.uia.invoke", UiActionKind::Invoke)),
        DriverAction::TypeText { text } => Some((
            "windows.uia.value_pattern",
            UiActionKind::AppendText {
                text: text.clone(),
                verify,
            },
        )),
        DriverAction::SetValue { value } => Some((
            "windows.uia.value_pattern",
            UiActionKind::SetValue {
                value: value.clone(),
                verify,
            },
        )),
        DriverAction::PerformSecondary { action } => Some((
            secondary_action_path(action)?,
            UiActionKind::Secondary {
                action: action.clone(),
                verify,
            },
        )),
        DriverAction::Scroll { dx, dy } => Some((
            "windows.uia.scroll",
            UiActionKind::Scroll { dx: *dx, dy: *dy },
        )),
        DriverAction::FocusWindow
        | DriverAction::DoubleClick
        | DriverAction::PressKey { .. }
        | DriverAction::Drag { .. } => None,
    }
}

fn ui_target(target: &DriverElementTarget) -> UiActionTarget {
    UiActionTarget {
        element_index: target.element_index,
        role: target.role.clone(),
        name: target.name.clone(),
        automation_id: target.automation_id.clone(),
        class_name: target.class_name.clone(),
    }
}

fn action_point(
    request: &DriverActionRequest,
    window: &WindowInfo,
    live_bounds: Option<adh_windows_bindings::PixelRect>,
) -> Option<(i32, i32)> {
    let relative = live_bounds
        .map(|bounds| {
            (
                round_i32(bounds.x + bounds.width / 2.0),
                round_i32(bounds.y + bounds.height / 2.0),
            )
        })
        .or_else(|| request.at.as_ref().map(point_pair))
        .or_else(|| {
            request.element.as_ref().and_then(|target| {
                target.bounds.as_ref().map(|bounds| {
                    (
                        round_i32(bounds.x + bounds.width / 2.0),
                        round_i32(bounds.y + bounds.height / 2.0),
                    )
                })
            })
        })
        .or_else(|| {
            matches!(&request.action, DriverAction::Scroll { .. }).then(|| {
                (
                    i32::try_from(window.bounds.width() / 2).unwrap_or(i32::MAX),
                    i32::try_from(window.bounds.height() / 2).unwrap_or(i32::MAX),
                )
            })
        })?;
    Some((
        window.bounds.left.saturating_add(relative.0),
        window.bounds.top.saturating_add(relative.1),
    ))
}

fn window_point(window: &WindowInfo, point: &Point) -> (i32, i32) {
    (
        window.bounds.left.saturating_add(round_i32(point.x)),
        window.bounds.top.saturating_add(round_i32(point.y)),
    )
}

fn point_pair(point: &Point) -> (i32, i32) {
    (round_i32(point.x), round_i32(point.y))
}

fn round_i32(value: f64) -> i32 {
    value
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

fn foreground_path(action: &DriverAction) -> &'static str {
    match action {
        DriverAction::Click | DriverAction::DoubleClick => "windows.send_input.foreground_mouse",
        DriverAction::TypeText { .. } | DriverAction::PressKey { .. } => {
            "windows.send_input.foreground_keyboard"
        }
        DriverAction::Scroll { .. } => "windows.send_input.foreground_wheel",
        DriverAction::Drag { .. } => "windows.send_input.foreground_drag",
        DriverAction::FocusWindow => "windows.win32.set_foreground",
        DriverAction::PerformSecondary { action } => {
            secondary_action_path(action).unwrap_or("windows.uia.secondary")
        }
        DriverAction::SetValue { .. } => "windows.uia.value_pattern",
    }
}

fn secondary_action_path(action: &str) -> Option<&'static str> {
    match action {
        "invoke" => Some("windows.uia.invoke"),
        "toggle" => Some("windows.uia.toggle"),
        "expand" | "collapse" => Some("windows.uia.expand_collapse"),
        "select" => Some("windows.uia.selection_item"),
        _ => None,
    }
}

fn unsupported_semantic_action(
    action: &DriverAction,
    attempted_paths: &[String],
    rejected_paths: &[DriverRejectedPath],
) -> ErrorInfo {
    ErrorInfo {
        code: "unsupported_action".into(),
        message: "The target does not expose the requested structured UIA action.".into(),
        recovery: Some("observe".into()),
        retryable: false,
        details: [
            ("action".into(), json!(action)),
            ("attempted_paths".into(), json!(attempted_paths)),
            ("rejected_paths".into(), json!(rejected_paths)),
        ]
        .into_iter()
        .collect(),
    }
}

fn foreground_result(value: ForegroundState) -> DriverForegroundResult {
    DriverForegroundResult {
        before_window_id: value.before_window_id,
        after_window_id: value.after_window_id,
        changed: value.changed,
        verified: value.verified,
    }
}

fn policy_gate(window: &WindowInfo) -> Result<(), ErrorInfo> {
    if !input_desktop_available()
        .map_err(|error| platform_error("desktop_locked", error, "unlock_desktop"))?
    {
        return Err(driver_error(
            "desktop_locked",
            "The interactive input desktop is unavailable.",
            Some("unlock_desktop"),
            true,
        ));
    }
    let app = window.app_id.to_ascii_lowercase();
    let class = window.class_name.to_ascii_lowercase();
    let denied = ["consent.exe", "credentialuibroker.exe", "logonui.exe"]
        .iter()
        .any(|value| app == *value)
        || class.contains("credential dialog");
    if denied {
        return Err(driver_error(
            "policy_denied",
            "Actions against Windows credential and secure-desktop surfaces are denied.",
            None,
            false,
        ));
    }
    let adh = current_process_security()
        .map_err(|error| platform_error("permission_denied", error, "restart_driver"))?;
    let target = process_security(window.process_id).map_err(|error| {
        platform_error("permission_denied", error, "run_target_at_same_integrity")
    })?;
    if integrity_rank(&target.integrity) > integrity_rank(&adh.integrity) && !adh.uiaccess {
        return Err(ErrorInfo {
            code: "permission_denied".into(),
            message: "The target window has a higher integrity level than ADH.".into(),
            recovery: Some("run_target_at_same_integrity".into()),
            retryable: false,
            details: [
                ("reason".into(), "uipi_blocked".into()),
                ("adh_integrity".into(), adh.integrity.into()),
                ("target_integrity".into(), target.integrity.into()),
            ]
            .into_iter()
            .collect(),
        });
    }
    Ok(())
}

fn integrity_rank(value: &str) -> u8 {
    match value {
        "untrusted" => 0,
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        "system" => 4,
        _ => u8::MAX,
    }
}

fn stale_driver_element(target: &DriverElementTarget) -> ErrorInfo {
    ErrorInfo {
        code: "stale_element".into(),
        message: format!(
            "Element {} no longer safely matches snapshot {}.",
            target.element_index, target.snapshot_id
        ),
        recovery: Some("observe".into()),
        retryable: true,
        details: [
            ("snapshot_id".into(), target.snapshot_id.clone().into()),
            ("element_index".into(), target.element_index.into()),
        ]
        .into_iter()
        .collect(),
    }
}

fn action_error(
    code: &str,
    message: &str,
    recovery: &str,
    attempted_paths: &[String],
    rejected_paths: &[DriverRejectedPath],
) -> ErrorInfo {
    ErrorInfo {
        code: code.into(),
        message: message.into(),
        recovery: Some(recovery.into()),
        retryable: true,
        details: [
            ("attempted_paths".into(), json!(attempted_paths)),
            ("rejected_paths".into(), json!(rejected_paths)),
        ]
        .into_iter()
        .collect(),
    }
}

fn wait_for_windows(
    timeout_ms: u64,
    matches: impl Fn(&WindowInfo) -> bool,
) -> Result<Vec<DriverWindow>, ErrorInfo> {
    if timeout_ms == 0 {
        return Ok(Vec::new());
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let windows = enumerate_windows()
            .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?
            .into_iter()
            .filter(&matches)
            .map(driver_window)
            .collect::<Vec<_>>();
        if !windows.is_empty() {
            return Ok(windows);
        }
        if Instant::now() >= deadline {
            return Ok(Vec::new());
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn unique_window(windows: Vec<WindowInfo>) -> Result<DriverWindow, ErrorInfo> {
    match windows.len() {
        0 => Err(driver_error(
            "window_not_found",
            "No window matched the supplied query.",
            Some("list_windows"),
            true,
        )),
        1 => Ok(driver_window(
            windows.into_iter().next().expect("length checked"),
        )),
        _ => Err(ErrorInfo {
            code: "window_ambiguous".into(),
            message: "Multiple windows matched the supplied query.".into(),
            recovery: Some("add_window_query_condition".into()),
            retryable: true,
            details: [(
                "candidates".into(),
                Value::Array(
                    windows
                        .iter()
                        .map(|window| {
                            json!({
                                "id": window.id,
                                "app": window.app_id,
                                "title": window.title,
                                "pid": window.process_id
                            })
                        })
                        .collect(),
                ),
            )]
            .into_iter()
            .collect(),
        }),
    }
}

fn driver_window(window: WindowInfo) -> DriverWindow {
    DriverWindow {
        window: WindowRef {
            app: window.app_id,
            id: WindowId::String(window.id),
            title: Some(window.title),
            pid: Some(window.process_id),
        },
        class_name: window.class_name,
        executable_path: window.executable_path,
        bounds: Rect {
            x: f64::from(window.bounds.left),
            y: f64::from(window.bounds.top),
            width: f64::from(window.bounds.width()),
            height: f64::from(window.bounds.height()),
        },
        dpi: window.dpi,
        visible: window.visible,
        minimized: window.minimized,
    }
}

fn launch_response(
    requested_id: String,
    started: bool,
    process_id: Option<u32>,
    windows: Vec<DriverWindow>,
) -> DriverLaunchResponse {
    let canonical_id = windows
        .first()
        .map(|window| window.window.app.clone())
        .unwrap_or(requested_id);
    let pid = windows
        .first()
        .and_then(|window| window.window.pid)
        .or(process_id);
    DriverLaunchResponse {
        app: AppRef {
            id: canonical_id.clone(),
            name: canonical_id,
            platform: Platform::Windows,
            is_running: pid.is_some(),
            pid,
            windows: windows.iter().map(|window| window.window.clone()).collect(),
        },
        started,
        windows,
    }
}

fn app_matches(window: &WindowInfo, app: &str) -> bool {
    let app = app.to_lowercase();
    window.app_id.eq_ignore_ascii_case(&app)
        || window
            .executable_path
            .as_deref()
            .is_some_and(|path| path.eq_ignore_ascii_case(&app))
        || window
            .executable_path
            .as_deref()
            .and_then(|path| Path::new(path).file_stem())
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(&app))
}

fn decode<T: DeserializeOwned>(value: &Value) -> Result<T, ErrorInfo> {
    serde_json::from_value(value.clone())
        .map_err(|error| driver_error("invalid_argument", error.to_string(), None, false))
}

fn to_value(value: impl Serialize) -> Result<Value, ErrorInfo> {
    serde_json::to_value(value).map_err(|error| {
        driver_error(
            "serialization_failed",
            error.to_string(),
            Some("restart_driver"),
            true,
        )
    })
}

fn platform_error(code: &str, error: io::Error, recovery: &str) -> ErrorInfo {
    driver_error(code, error.to_string(), Some(recovery), true)
}

fn driver_error(
    code: &str,
    message: impl Into<String>,
    recovery: Option<&str>,
    retryable: bool,
) -> ErrorInfo {
    ErrorInfo {
        code: code.into(),
        message: message.into(),
        recovery: recovery.map(str::to_owned),
        retryable,
        details: Default::default(),
    }
}

fn monitor_parent(parent_pid: u32, status_path: PathBuf) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(250));
        if !process_is_running(parent_pid).unwrap_or(false) {
            let _ = fs::remove_file(&status_path);
            std::process::exit(0);
        }
    });
}

fn parse_options(arguments: impl Iterator<Item = String>) -> io::Result<HashMap<String, String>> {
    let mut options = HashMap::new();
    let mut arguments = arguments.peekable();
    while let Some(name) = arguments.next() {
        if !name.starts_with("--") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unexpected argument {name}"),
            ));
        }
        let value = arguments.next().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("{name} needs a value"))
        })?;
        options.insert(name, value);
    }
    Ok(options)
}

fn required<'a>(options: &'a HashMap<String, String>, name: &str) -> io::Result<&'a str> {
    options.get(name).map(String::as_str).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("missing required option {name}"),
        )
    })
}

fn required_path(options: &HashMap<String, String>, name: &str) -> io::Result<PathBuf> {
    Ok(PathBuf::from(required(options, name)?))
}

fn write_status(path: &Path, status: &DriverStatus<'_>) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "status path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("json.tmp");
    let payload = serde_json::to_vec_pretty(status).map_err(io::Error::other)?;
    fs::write(&temporary, payload)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use adh_protocol::DriverGetWindowRequest;

    use super::{app_matches, integrity_rank, unique_window};
    use adh_windows_bindings::{NativeRect, WindowInfo};

    fn window(id: &str, title: &str) -> WindowInfo {
        WindowInfo {
            id: id.into(),
            process_id: 1,
            title: title.into(),
            class_name: "Notepad".into(),
            app_id: "notepad.exe".into(),
            executable_path: Some(r"C:\Windows\System32\notepad.exe".into()),
            visible: true,
            minimized: false,
            bounds: NativeRect {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            },
            dpi: 96,
        }
    }

    #[test]
    fn app_matching_accepts_name_stem_and_full_path() {
        let window = window("hwnd:1", "Untitled - Notepad");
        assert!(app_matches(&window, "notepad.exe"));
        assert!(app_matches(&window, "notepad"));
        assert!(app_matches(&window, r"C:\Windows\System32\notepad.exe"));
    }

    #[test]
    fn zero_and_ambiguous_window_matches_are_structured() {
        assert_eq!(
            unique_window(Vec::new()).unwrap_err().code,
            "window_not_found"
        );
        assert_eq!(
            unique_window(vec![window("hwnd:1", "A"), window("hwnd:2", "A")])
                .unwrap_err()
                .code,
            "window_ambiguous"
        );
        let _ = DriverGetWindowRequest::default();
    }

    #[test]
    fn integrity_order_matches_windows_uipi_order() {
        assert!(integrity_rank("low") < integrity_rank("medium"));
        assert!(integrity_rank("medium") < integrity_rank("high"));
        assert!(integrity_rank("high") < integrity_rank("system"));
    }
}
