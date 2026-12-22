use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::{Duration, Instant};

use adh_protocol::{
    AppRef, DisplayRef, DriverAction, DriverActionRequest, DriverActionResponse, DriverCapture,
    DriverDesktopDragRequest, DriverDesktopObservation, DriverElementTarget,
    DriverForegroundResult, DriverGetDisplayRequest, DriverGetWindowRequest,
    DriverGlobalKeyRequest, DriverLaunchRequest, DriverLaunchResponse, DriverListAppsRequest,
    DriverListDisplaysRequest, DriverListWindowsRequest, DriverObservation,
    DriverObserveDesktopRequest, DriverObserveRequest, DriverPointGuard, DriverRejectedPath,
    DriverTree, DriverWindow, ElementSummary, ErrorInfo, Platform, Point, Rect, RequestEnvelope,
    ResponseEnvelope, SecondaryAction, WindowId, WindowRef,
};
use adh_windows_bindings::{
    activate_application, capture_display_to_png, capture_window_to_png, current_process_security,
    current_session_identity, discover_installed_apps, display_for_window, ensure_foreground,
    enumerate_displays, enumerate_windows, focus_exposed_caption, focus_with_alt_unlock,
    foreground_window, initialize_per_monitor_dpi_awareness, input_desktop_available,
    install_crash_handler, perform_uia_action, process_is_running, process_security,
    read_control_tree, resolve_display, resolve_window, search_path_executable, send_key_tokens,
    send_mouse_click, send_mouse_double_click, send_mouse_drag, send_mouse_move, send_text_input,
    send_wheel_input, AppLaunchKind, DisplayInfo, ForegroundState, InstalledApp, NamedPipeServer,
    UiActionError, UiActionKind, UiActionTarget, UiTreeError, WindowInfo,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_ERROR_CANDIDATES: usize = 8;
const MAX_CANDIDATE_TEXT_CHARS: usize = 160;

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
    if pipe_name != session.driver_pipe_name() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "driver pipe name does not match the current user and terminal session",
        ));
    }
    // Advertise readiness only once the first pipe instance can accept a client.
    let mut first = Some(NamedPipeServer::create(&pipe_name, &session.user_sid)?);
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
        let server = match first.take() {
            Some(server) => server,
            None => NamedPipeServer::create(&pipe_name, &session.user_sid)?,
        };
        let connection = match server.accept() {
            Err(e) if disconnected(&e) => continue,
            result => result?,
        };
        let caller = match connection.client_identity() {
            Err(e) if disconnected(&e) => continue,
            result => result?,
        };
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
        if let Err(e) = connection.write_frame(&payload) {
            if !disconnected(&e) {
                return Err(e);
            }
            // The caller can time out after a desktop action has already run.
            // Drop only this connection, never replay the request.
        }
    }
}

fn disconnected(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    ) || matches!(e.raw_os_error(), Some(109 | 232 | 233))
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
            "computer.list_apps" => decode::<DriverListAppsRequest>(&request.params)
                .and_then(list_apps)
                .and_then(to_value),
            "computer.list_displays" => decode::<DriverListDisplaysRequest>(&request.params)
                .and_then(list_displays)
                .and_then(to_value),
            "computer.get_display" => decode::<DriverGetDisplayRequest>(&request.params)
                .and_then(get_display)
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
            "computer.observe_desktop" => decode::<DriverObserveDesktopRequest>(&request.params)
                .and_then(observe_desktop)
                .and_then(to_value),
            "computer.press_global_key" => decode::<DriverGlobalKeyRequest>(&request.params)
                .and_then(press_global_key)
                .and_then(to_value),
            "computer.drag_desktop" => decode::<DriverDesktopDragRequest>(&request.params)
                .and_then(drag_desktop)
                .and_then(to_value),
            "computer.focus_window"
            | "computer.click"
            | "computer.double_click"
            | "computer.hover"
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
        filter_windows_by_app(&mut windows, &app);
    }
    Ok(windows.into_iter().map(driver_window).collect())
}

fn get_window(request: DriverGetWindowRequest) -> Result<DriverWindow, ErrorInfo> {
    let query = json!({
        "window_id": request.window_id.as_ref().map(compact_window_id),
        "app": request.app.as_deref().map(compact_text),
        "title_contains": request.title_contains.as_deref().map(compact_text),
        "pid": request.pid,
    });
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
            filter_windows_by_app(&mut windows, &app);
        }
        if let Some(title) = request.title_contains {
            let title = title.to_lowercase();
            windows.retain(|window| window.title.to_lowercase().contains(&title));
        }
        if let Some(pid) = request.pid {
            windows.retain(|window| window.process_id == pid);
        }
    }
    unique_window(windows, query)
}

fn list_apps(_request: DriverListAppsRequest) -> Result<Vec<AppRef>, ErrorInfo> {
    let windows = enumerate_windows()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?;
    let installed = discover_installed_apps()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?;
    Ok(public_app_inventory(installed, &windows))
}

fn list_displays(_request: DriverListDisplaysRequest) -> Result<Vec<DisplayRef>, ErrorInfo> {
    enumerate_displays()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))
        .map(|displays| displays.into_iter().map(public_display).collect())
}

fn get_display(request: DriverGetDisplayRequest) -> Result<DisplayRef, ErrorInfo> {
    let selectors = usize::from(request.display_id.is_some())
        + usize::from(request.window_id.is_some())
        + usize::from(request.primary);
    if selectors != 1 {
        return Err(driver_error(
            "invalid_argument",
            "exactly one display selector is required",
            None,
            false,
        ));
    }
    let display = if let Some(id) = request.display_id {
        resolve_display(&id)
    } else if let Some(window_id) = request.window_id {
        display_for_window(&window_id)
    } else {
        enumerate_displays().and_then(|displays| {
            displays
                .into_iter()
                .find(|display| display.primary)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "primary display not found"))
        })
    }
    .map_err(|error| platform_error("display_not_found", error, "list_displays"))?;
    Ok(public_display(display))
}

fn observe_desktop(
    request: DriverObserveDesktopRequest,
) -> Result<DriverDesktopObservation, ErrorInfo> {
    let display = validate_display_ref(&request.display)?;
    let result = capture_display_to_png(display.bounds, Path::new(&request.screenshot_path))
        .map_err(|error| platform_error("capture_unavailable", error, "observe_desktop"))?;
    Ok(DriverDesktopObservation {
        display: public_display(display),
        foreground_window: foreground_window().ok().map(driver_window),
        capture: DriverCapture {
            path: request.screenshot_path,
            width: result.width,
            height: result.height,
            media_type: result.media_type.into(),
            backend: result.backend.into(),
            fallback_reason: result.fallback_reason,
        },
    })
}

fn press_global_key(request: DriverGlobalKeyRequest) -> Result<DriverActionResponse, ErrorInfo> {
    if request.key.trim().is_empty() {
        return Err(driver_error(
            "invalid_argument",
            "key cannot be empty",
            None,
            false,
        ));
    }
    global_policy_gate()?;
    let foreground = foreground_window()
        .map_err(|error| platform_error("foreground_swap_failed", error, "observe_desktop"))?;
    if request
        .expected_foreground_window_id
        .as_deref()
        .is_some_and(|expected| expected != foreground.id)
    {
        return Err(ErrorInfo {
            code: "foreground_mismatch".into(),
            message: "The foreground window changed before the global shortcut was sent.".into(),
            recovery: Some("focus_expected_window".into()),
            retryable: true,
            details: [
                (
                    "expected_window_id".into(),
                    json!(request.expected_foreground_window_id),
                ),
                ("actual_window_id".into(), json!(foreground.id)),
            ]
            .into_iter()
            .collect(),
        });
    }
    policy_gate(&foreground)?;
    send_key_tokens(&[request.key]).map_err(|error| {
        action_error(
            "action_failed",
            &error.to_string(),
            "observe_desktop",
            &["windows.send_input.global_keyboard".into()],
            &[],
        )
    })?;
    Ok(DriverActionResponse {
        attempted_paths: vec!["windows.send_input.global_keyboard".into()],
        rejected_paths: Vec::new(),
        action_path: "windows.send_input.global_keyboard".into(),
        fallback_used: false,
        relocated: false,
        foreground: None,
        verified: true,
    })
}

fn drag_desktop(request: DriverDesktopDragRequest) -> Result<DriverActionResponse, ErrorInfo> {
    global_policy_gate()?;
    let display = validate_display_ref(&request.display)?;
    validate_display_point(&display, &request.start)?;
    validate_display_point(&display, &request.end)?;
    let foreground = foreground_window()
        .map_err(|error| platform_error("foreground_swap_failed", error, "observe_desktop"))?;
    policy_gate(&foreground)?;
    let start = display_point(&display, &request.start);
    let end = display_point(&display, &request.end);
    send_mouse_drag(start, end).map_err(|error| {
        action_error(
            "action_failed",
            &error.to_string(),
            "observe_desktop",
            &["windows.send_input.desktop_drag".into()],
            &[],
        )
    })?;
    Ok(DriverActionResponse {
        attempted_paths: vec!["windows.send_input.desktop_drag".into()],
        rejected_paths: Vec::new(),
        action_path: "windows.send_input.desktop_drag".into(),
        fallback_used: false,
        relocated: false,
        foreground: None,
        verified: true,
    })
}

fn public_display(display: DisplayInfo) -> DisplayRef {
    DisplayRef {
        id: display.id,
        name: display.name,
        primary: display.primary,
        bounds: native_rect(display.bounds),
        work_area: native_rect(display.work_area),
        scale: f64::from(display.dpi) / 96.0,
        topology_generation: display.topology_generation,
    }
}

fn native_rect(rect: adh_windows_bindings::NativeRect) -> Rect {
    Rect {
        x: f64::from(rect.left),
        y: f64::from(rect.top),
        width: f64::from(rect.right.saturating_sub(rect.left)),
        height: f64::from(rect.bottom.saturating_sub(rect.top)),
    }
}

fn validate_display_ref(display: &DisplayRef) -> Result<DisplayInfo, ErrorInfo> {
    let current = resolve_display(&display.id)
        .map_err(|error| platform_error("display_not_found", error, "list_displays"))?;
    if current.topology_generation != display.topology_generation {
        return Err(ErrorInfo {
            code: "stale_display_topology".into(),
            message: "The display topology changed after this DisplayRef was created.".into(),
            recovery: Some("list_displays_and_observe_again".into()),
            retryable: true,
            details: [
                ("display_id".into(), display.id.clone().into()),
                (
                    "expected_topology_generation".into(),
                    display.topology_generation.clone().into(),
                ),
                (
                    "actual_topology_generation".into(),
                    current.topology_generation.clone().into(),
                ),
            ]
            .into_iter()
            .collect(),
        });
    }
    Ok(current)
}

fn validate_display_point(display: &DisplayInfo, point: &Point) -> Result<(), ErrorInfo> {
    let width = i32::try_from(display.bounds.width()).unwrap_or(i32::MAX);
    let height = i32::try_from(display.bounds.height()).unwrap_or(i32::MAX);
    let x = round_i32(point.x);
    let y = round_i32(point.y);
    if x < 0 || y < 0 || x >= width || y >= height {
        return Err(ErrorInfo {
            code: "desktop_point_out_of_bounds".into(),
            message: "The desktop point lies outside the selected display.".into(),
            recovery: Some("observe_desktop".into()),
            retryable: true,
            details: [
                ("display_id".into(), display.id.clone().into()),
                ("point".into(), json!(point)),
                ("width".into(), width.into()),
                ("height".into(), height.into()),
            ]
            .into_iter()
            .collect(),
        });
    }
    Ok(())
}

fn display_point(display: &DisplayInfo, point: &Point) -> (i32, i32) {
    (
        display.bounds.left.saturating_add(round_i32(point.x)),
        display.bounds.top.saturating_add(round_i32(point.y)),
    )
}

fn global_policy_gate() -> Result<(), ErrorInfo> {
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
    Ok(())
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
    let resolved = if let Some(app) = request.app {
        resolve_launch_query(&app)?
    } else {
        let aumid = request.aumid.expect("exclusive identity checked");
        InstalledApp {
            canonical_id: format!("aumid:{aumid}"),
            name: aumid.clone(),
            target: aumid,
            kind: AppLaunchKind::Aumid,
        }
    };
    let existing = enumerate_windows()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?
        .into_iter()
        .filter(|window| installed_app_matches(window, &resolved))
        .map(driver_window)
        .collect::<Vec<_>>();
    if request.args.is_empty() && !existing.is_empty() {
        let pid = existing.first().and_then(|window| window.window.pid);
        return Ok(launch_response(&resolved, false, pid, existing));
    }
    let existing_ids = existing
        .iter()
        .filter_map(|window| match &window.window.id {
            WindowId::String(id) => Some(id.clone()),
            WindowId::Integer(_) => None,
        })
        .collect::<HashSet<_>>();
    match resolved.kind {
        AppLaunchKind::Executable => {
            let child = Command::new(&resolved.target)
                .args(&request.args)
                .spawn()
                .map_err(|error| launch_failure(&resolved, error, "verify_executable_access"))?;
            let pid = child.id();
            let windows = wait_for_windows(request.wait_for_window_ms, |window| {
                window.process_id == pid
                    || (installed_app_matches(window, &resolved)
                        && !existing_ids.contains(&window.id))
            })?;
            Ok(launch_response(&resolved, true, Some(pid), windows))
        }
        AppLaunchKind::Aumid => {
            let pid = activate_application(&resolved.target, &request.args)
                .map_err(|error| launch_failure(&resolved, error, "verify_aumid_registration"))?;
            let windows = wait_for_windows(request.wait_for_window_ms, |window| {
                window.process_id == pid
            })?;
            Ok(launch_response(&resolved, true, Some(pid), windows))
        }
    }
}

fn observe(request: DriverObserveRequest) -> Result<DriverObservation, ErrorInfo> {
    let window = resolve_window(&request.window_id)
        .map_err(|error| platform_error("window_not_found", error, "get_window"))?;
    let display = display_for_window(&request.window_id)
        .map(public_display)
        .map_err(|error| platform_error("display_not_found", error, "list_displays"))?;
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
            .map_err(uia_observation_error)?;
        let elements = tree
            .elements
            .iter()
            .map(|element| ElementSummary {
                element_index: element.index,
                parent_index: element.parent_index,
                depth: element.depth,
                role: element.role.clone(),
                name: element.name.clone(),
                value: element.value.clone().map_or(Value::Null, Value::String),
                automation_id: element.automation_id.clone(),
                class_name: element.class_name.clone(),
                bounds: element.bounds.map(|bounds| Rect {
                    x: bounds.x,
                    y: bounds.y,
                    width: bounds.width,
                    height: bounds.height,
                }),
                states: public_element_states(
                    element.enabled,
                    element.visible,
                    element.keyboard_focusable,
                    element.focused,
                ),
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
            capture_failures: tree
                .capture_failures
                .iter()
                .map(|failure| {
                    json!({
                        "attempt": failure.attempt,
                        "stage": failure.stage,
                        "message": failure.message,
                        "hresult": failure.hresult,
                    })
                })
                .collect(),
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
        let result = capture_window_to_png(&request.window_id, Path::new(&path))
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
        display,
        tree,
        capture,
    })
}

fn public_element_states(
    enabled: bool,
    visible: bool,
    keyboard_focusable: bool,
    focused: bool,
) -> Vec<String> {
    [
        enabled.then_some("enabled".to_owned()),
        // `visible` is the negated UIA IsOffscreen provider property. It is
        // intentionally not a screenshot intersection or containment result.
        visible.then_some("visible".to_owned()),
        keyboard_focusable.then_some("keyboard_focusable".to_owned()),
        focused.then_some("focused".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect()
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
    if let Some(guard) = request.point_guard.as_ref() {
        validate_point_guard(&window, request.at.as_ref(), guard)?;
    }
    let mut attempted_paths = Vec::new();
    let mut rejected_paths = Vec::new();
    let mut relocated = false;
    let mut live_bounds = None;

    if matches!(&request.action, DriverAction::FocusWindow) {
        let primary = "windows.win32.set_foreground";
        let (foreground, path) = focus_with_recovery(
            &window,
            hwnd,
            primary,
            &mut attempted_paths,
            &mut rejected_paths,
        )?;
        return Ok(DriverActionResponse {
            attempted_paths,
            rejected_paths,
            action_path: path.into(),
            fallback_used: path != primary,
            relocated: false,
            foreground: Some(foreground_result(foreground)),
            verified: true,
        });
    }

    let semantic_only = matches!(&request.action, DriverAction::PerformSecondary { .. });
    let semantic_foreground = if semantic_only && request.delivery == "foreground" {
        let (foreground, _) = focus_with_recovery(
            &window,
            hwnd,
            "windows.win32.set_foreground",
            &mut attempted_paths,
            &mut rejected_paths,
        )?;
        Some(foreground)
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
                    if reason == "verification_failed"
                        && !matches!(&request.action, DriverAction::SetValue { .. })
                    {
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
    let (foreground, _) = focus_with_recovery(
        &window,
        hwnd,
        path,
        &mut attempted_paths,
        &mut rejected_paths,
    )?;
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
        DriverAction::Hover => {
            let point = point.ok_or_else(|| {
                driver_error(
                    "stale_element",
                    "The hover target has no usable bounds.",
                    Some("observe"),
                    true,
                )
            })?;
            send_mouse_move(point.0, point.1)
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
        DriverAction::SetValue { value } => {
            let point = point.ok_or_else(|| {
                driver_error(
                    "stale_element",
                    "The set_value target has no usable bounds.",
                    Some("observe"),
                    true,
                )
            })?;
            send_mouse_click(point.0, point.1).and_then(|()| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                send_key_tokens(&["CTRL+A".into(), "BACKSPACE".into()])?;
                std::thread::sleep(std::time::Duration::from_millis(15));
                if value.is_empty() {
                    Ok(())
                } else {
                    send_text_input(value)
                }
            })
        }
        DriverAction::FocusWindow | DriverAction::PerformSecondary { .. } => {
            unreachable!("handled before foreground dispatch")
        }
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

fn validate_point_guard(
    window: &WindowInfo,
    point: Option<&Point>,
    guard: &DriverPointGuard,
) -> Result<(), ErrorInfo> {
    let point = point.ok_or_else(|| {
        driver_error(
            "invalid_argument",
            "point_guard requires a point target",
            None,
            false,
        )
    })?;
    validate_point_guard_geometry(window, point, guard)?;

    let current_display = display_for_window(&window.id)
        .map_err(|error| platform_error("display_not_found", error, "observe"))?;
    if current_display.id != guard.display.id
        || current_display.topology_generation != guard.display.topology_generation
    {
        return Err(stale_observation_error(
            guard,
            "display_topology_changed",
            [
                ("actual_display_id".into(), current_display.id.into()),
                (
                    "actual_topology_generation".into(),
                    current_display.topology_generation.into(),
                ),
            ]
            .into_iter()
            .collect(),
        ));
    }

    let foreground = foreground_window()
        .map_err(|error| platform_error("foreground_swap_failed", error, "observe"))?;
    if foreground.id != window.id {
        return Err(ErrorInfo {
            code: "foreground_mismatch".into(),
            message: "The foreground window changed after the guarded observation.".into(),
            recovery: Some("focus_expected_window_and_observe_again".into()),
            retryable: true,
            details: [
                ("snapshot_id".into(), guard.snapshot_id.clone().into()),
                ("expected_window_id".into(), window.id.clone().into()),
                ("actual_window_id".into(), foreground.id.into()),
            ]
            .into_iter()
            .collect(),
        });
    }
    Ok(())
}

fn validate_point_guard_geometry(
    window: &WindowInfo,
    point: &Point,
    guard: &DriverPointGuard,
) -> Result<(), ErrorInfo> {
    if point.x < 0.0
        || point.y < 0.0
        || point.x >= f64::from(guard.screenshot_width)
        || point.y >= f64::from(guard.screenshot_height)
    {
        return Err(driver_error(
            "invalid_argument",
            "The guarded point lies outside the observation screenshot.",
            Some("observe"),
            false,
        ));
    }

    let current_bounds = native_rect(window.bounds);
    if current_bounds != guard.window_bounds || window.dpi != guard.window_dpi {
        return Err(stale_observation_error(
            guard,
            "window_geometry_changed",
            [
                ("actual_window_bounds".into(), json!(current_bounds)),
                ("actual_window_dpi".into(), window.dpi.into()),
            ]
            .into_iter()
            .collect(),
        ));
    }

    Ok(())
}

fn stale_observation_error(
    guard: &DriverPointGuard,
    reason: &str,
    mut details: BTreeMap<String, Value>,
) -> ErrorInfo {
    details.insert("snapshot_id".into(), guard.snapshot_id.clone().into());
    details.insert("reason".into(), reason.into());
    details.insert("expected_window_bounds".into(), json!(guard.window_bounds));
    details.insert("expected_window_dpi".into(), guard.window_dpi.into());
    details.insert(
        "expected_display_id".into(),
        guard.display.id.clone().into(),
    );
    details.insert(
        "expected_topology_generation".into(),
        guard.display.topology_generation.clone().into(),
    );
    ErrorInfo {
        code: "stale_observation".into(),
        message: "The window or display changed after the point observation.".into(),
        recovery: Some("observe".into()),
        retryable: true,
        details,
    }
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
        | DriverAction::Hover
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
        DriverAction::Click | DriverAction::DoubleClick | DriverAction::Hover => {
            "windows.send_input.foreground_mouse"
        }
        DriverAction::TypeText { .. }
        | DriverAction::PressKey { .. }
        | DriverAction::SetValue { .. } => "windows.send_input.foreground_keyboard",
        DriverAction::Scroll { .. } => "windows.send_input.foreground_wheel",
        DriverAction::Drag { .. } => "windows.send_input.foreground_drag",
        DriverAction::FocusWindow => "windows.win32.set_foreground",
        DriverAction::PerformSecondary { action } => {
            secondary_action_path(action).unwrap_or("windows.uia.secondary")
        }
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

fn focus_with_recovery(
    target: &WindowInfo,
    hwnd: isize,
    primary_path: &'static str,
    attempted_paths: &mut Vec<String>,
    rejected_paths: &mut Vec<DriverRejectedPath>,
) -> Result<(ForegroundState, &'static str), ErrorInfo> {
    attempted_paths.push(primary_path.into());
    match ensure_foreground(hwnd) {
        Ok(state) => Ok((state, primary_path)),
        Err(error) => {
            rejected_paths.push(DriverRejectedPath {
                path: primary_path.into(),
                reason: error.to_string(),
            });
            let fallback = "windows.win32.activate_caption";
            attempted_paths.push(fallback.into());
            match focus_exposed_caption(hwnd) {
                Ok(state) => Ok((state, fallback)),
                Err(caption_error) => {
                    rejected_paths.push(DriverRejectedPath {
                        path: fallback.into(),
                        reason: caption_error.to_string(),
                    });
                    let alt_fallback = "windows.win32.alt_unlock_foreground";
                    attempted_paths.push(alt_fallback.into());
                    match focus_with_alt_unlock(hwnd) {
                        Ok(state) => Ok((state, alt_fallback)),
                        Err(alt_error) => Err(focus_failure(
                            target,
                            &alt_error,
                            attempted_paths,
                            rejected_paths,
                        )),
                    }
                }
            }
        }
    }
}

fn focus_failure(
    target: &WindowInfo,
    cause: &io::Error,
    attempted_paths: &[String],
    rejected_paths: &[DriverRejectedPath],
) -> ErrorInfo {
    let active = foreground_window().ok();
    let message = match active.as_ref() {
        Some(active) if !active.title.trim().is_empty() => format!(
            "Windows did not activate the resolved target {}; current foreground is {} ({}: {}). Handle or dismiss the blocking window before retrying foreground input.",
            target.id, active.id, active.app_id, active.title
        ),
        Some(active) => format!(
            "Windows did not activate the resolved target {}; current foreground is {} ({}, class {}). Inspect the desktop for a blocking window before retrying foreground input.",
            target.id, active.id, active.app_id, active.class_name
        ),
        None => format!(
            "Windows did not activate the resolved target {}. Inspect the desktop for a blocking window before retrying foreground input.",
            target.id
        ),
    };
    let mut error = action_error(
        "foreground_swap_failed",
        &message,
        "observe_desktop",
        attempted_paths,
        rejected_paths,
    );
    error
        .details
        .insert("cause".into(), json!(cause.to_string()));
    error
        .details
        .insert("target_window_id".into(), json!(target.id));
    error
        .details
        .insert("input_dispatched".into(), json!(false));
    if let Some(active) = active {
        error.details.insert(
            "foreground_at_diagnosis".into(),
            json!({
                "window_id": active.id,
                "app": active.app_id,
                "title": active.title,
                "process_id": active.process_id,
                "class": active.class_name,
                "width": active.bounds.width(),
                "height": active.bounds.height(),
                "visible": active.visible,
                "minimized": active.minimized,
            }),
        );
    }
    error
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

fn public_app_inventory(installed: Vec<InstalledApp>, windows: &[WindowInfo]) -> Vec<AppRef> {
    let mut apps = BTreeMap::<String, (InstalledApp, Vec<WindowRef>)>::new();
    for app in installed {
        let matching = windows
            .iter()
            .filter(|window| installed_app_matches(window, &app))
            .cloned()
            .map(driver_window)
            .map(|window| window.window)
            .collect();
        apps.insert(app.canonical_id.to_lowercase(), (app, matching));
    }
    for window in windows {
        let Some(path) = window.executable_path.as_deref() else {
            continue;
        };
        let app = executable_app_from_path(path, None);
        let entry = apps
            .entry(app.canonical_id.to_lowercase())
            .or_insert_with(|| (app, Vec::new()));
        if !entry
            .1
            .iter()
            .any(|item| item.id == WindowId::String(window.id.clone()))
        {
            entry.1.push(driver_window(window.clone()).window);
        }
    }
    let mut result = apps
        .into_values()
        .map(|(app, windows)| {
            let pid = windows.first().and_then(|window| window.pid);
            AppRef {
                id: app.canonical_id,
                name: app.name,
                platform: Platform::Windows,
                is_running: !windows.is_empty(),
                pid,
                windows,
            }
        })
        .collect::<Vec<_>>();
    result.sort_by(|left, right| {
        right
            .is_running
            .cmp(&left.is_running)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.id.to_lowercase().cmp(&right.id.to_lowercase()))
    });
    result
}

fn resolve_launch_query(query: &str) -> Result<InstalledApp, ErrorInfo> {
    let query = query.trim();
    if query.is_empty() {
        return Err(invalid_app_query("application query cannot be empty"));
    }
    if let Some(target) = query.strip_prefix("aumid:") {
        if target.is_empty() {
            return Err(invalid_app_query("canonical AUMID cannot be empty"));
        }
        return Ok(InstalledApp {
            canonical_id: query.to_owned(),
            name: target.to_owned(),
            target: target.to_owned(),
            kind: AppLaunchKind::Aumid,
        });
    }
    if let Some(target) = query.strip_prefix("exe:") {
        return executable_query(target, query);
    }
    if Path::new(query).is_absolute() || query.contains('\\') || query.contains('/') {
        return executable_query(query, query);
    }

    let mut inventory = discover_installed_apps()
        .map_err(|error| platform_error("driver_unavailable", error, "restart_driver"))?;
    if let Some(path) = search_path_executable(query) {
        inventory.push(executable_app_from_path(&path, None));
    }
    let query_lower = query.to_lowercase();
    let mut ranked = inventory
        .iter()
        .filter_map(|app| app_match_score(app, &query_lower).map(|score| (score, app.clone())))
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        left.0.cmp(&right.0).then_with(|| {
            left.1
                .canonical_id
                .to_lowercase()
                .cmp(&right.1.canonical_id.to_lowercase())
        })
    });
    ranked.dedup_by(|left, right| {
        left.1
            .canonical_id
            .eq_ignore_ascii_case(&right.1.canonical_id)
    });
    let Some(best_score) = ranked.first().map(|item| item.0) else {
        let candidates = inventory
            .iter()
            .filter(|app| {
                app.name.to_lowercase().contains(&query_lower)
                    || app.target.to_lowercase().contains(&query_lower)
            })
            .cloned()
            .collect::<Vec<_>>();
        return Err(app_not_found(query, &candidates));
    };
    let best = ranked
        .into_iter()
        .take_while(|item| item.0 == best_score)
        .map(|item| item.1)
        .collect::<Vec<_>>();
    if best.len() != 1 {
        return Err(app_ambiguous(query, &best));
    }
    Ok(best.into_iter().next().expect("one best app"))
}

fn executable_query(target: &str, query: &str) -> Result<InstalledApp, ErrorInfo> {
    let path = fs::canonicalize(target).map_err(|error| ErrorInfo {
        code: "app_not_found".into(),
        message: format!("Executable application was not found: {error}"),
        recovery: Some("list_apps".into()),
        retryable: false,
        details: [
            ("query".into(), Value::String(compact_text(query))),
            (
                "resolution_stage".into(),
                Value::String("explicit_executable".into()),
            ),
            ("retry_same_query".into(), Value::Bool(false)),
            ("candidates".into(), Value::Array(Vec::new())),
            ("candidate_count".into(), Value::from(0)),
            ("candidates_truncated".into(), Value::Bool(false)),
        ]
        .into_iter()
        .collect(),
    })?;
    if !path.is_file() {
        return Err(app_not_found(query, &[]));
    }
    Ok(executable_app_from_path(&path.display().to_string(), None))
}

fn app_match_score(app: &InstalledApp, query: &str) -> Option<u8> {
    let id = app.canonical_id.to_lowercase();
    let target = app.target.to_lowercase();
    let name = app.name.to_lowercase();
    let filename = Path::new(&app.target)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let stem = Path::new(&app.target)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if id == query || target == query {
        Some(0)
    } else if filename == query {
        Some(1)
    } else if stem == query {
        Some(2)
    } else if name == query {
        Some(3)
    } else if name.contains(query) || target.contains(query) {
        Some(4)
    } else {
        None
    }
}

fn app_not_found(query: &str, candidates: &[InstalledApp]) -> ErrorInfo {
    app_resolution_error(
        "app_not_found",
        "No installed application matched the supplied query.",
        "list_apps",
        query,
        candidates,
        false,
    )
}

fn app_ambiguous(query: &str, candidates: &[InstalledApp]) -> ErrorInfo {
    app_resolution_error(
        "app_ambiguous",
        "Multiple installed applications matched the supplied query.",
        "launch_with_canonical_app_id",
        query,
        candidates,
        true,
    )
}

fn app_resolution_error(
    code: &str,
    message: &str,
    recovery: &str,
    query: &str,
    candidates: &[InstalledApp],
    retryable: bool,
) -> ErrorInfo {
    let candidate_count = candidates.len();
    let compact = candidates
        .iter()
        .take(MAX_ERROR_CANDIDATES)
        .map(|app| {
            json!({
                "id": compact_text(&app.canonical_id),
                "name": compact_text(&app.name),
                "launch_kind": launch_kind(app.kind),
            })
        })
        .collect();
    ErrorInfo {
        code: code.into(),
        message: message.into(),
        recovery: Some(recovery.into()),
        retryable,
        details: [
            ("query".into(), Value::String(compact_text(query))),
            (
                "resolution_stage".into(),
                Value::String("installed_app_resolver".into()),
            ),
            ("retry_same_query".into(), Value::Bool(false)),
            ("candidates".into(), Value::Array(compact)),
            ("candidate_count".into(), Value::from(candidate_count)),
            (
                "candidates_truncated".into(),
                Value::Bool(candidate_count > MAX_ERROR_CANDIDATES),
            ),
        ]
        .into_iter()
        .collect(),
    }
}

fn invalid_app_query(message: &str) -> ErrorInfo {
    driver_error("invalid_argument", message, None, false)
}

fn launch_failure(app: &InstalledApp, error: io::Error, recovery: &str) -> ErrorInfo {
    ErrorInfo {
        code: "launch_failed".into(),
        message: error.to_string(),
        recovery: Some(recovery.into()),
        retryable: false,
        details: [
            (
                "app_id".into(),
                Value::String(compact_text(&app.canonical_id)),
            ),
            (
                "launch_kind".into(),
                Value::String(launch_kind(app.kind).into()),
            ),
            ("resolution_stage".into(), Value::String("dispatch".into())),
            ("retry_same_query".into(), Value::Bool(false)),
        ]
        .into_iter()
        .collect(),
    }
}

fn filter_windows_by_app(windows: &mut Vec<WindowInfo>, query: &str) {
    let direct = windows
        .iter()
        .filter(|window| app_matches(window, query))
        .cloned()
        .collect::<Vec<_>>();
    if !direct.is_empty() {
        *windows = direct;
        return;
    }
    if let Ok(app) = resolve_launch_query(query) {
        windows.retain(|window| installed_app_matches(window, &app));
    } else {
        windows.clear();
    }
}

fn installed_app_matches(window: &WindowInfo, app: &InstalledApp) -> bool {
    match app.kind {
        AppLaunchKind::Executable => window
            .executable_path
            .as_deref()
            .is_some_and(|path| path.eq_ignore_ascii_case(&app.target)),
        AppLaunchKind::Aumid => window.app_id.eq_ignore_ascii_case(&app.target),
    }
}

fn executable_app_from_path(path: &str, name: Option<&str>) -> InstalledApp {
    let canonical =
        normalize_windows_path(fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path)));
    let target = canonical.display().to_string();
    let name = name
        .map(str::to_owned)
        .or_else(|| {
            canonical
                .file_stem()
                .and_then(|value| value.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| target.clone());
    InstalledApp {
        canonical_id: format!("exe:{target}"),
        name,
        target,
        kind: AppLaunchKind::Executable,
    }
}

fn normalize_windows_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

fn launch_kind(kind: AppLaunchKind) -> &'static str {
    match kind {
        AppLaunchKind::Executable => "executable",
        AppLaunchKind::Aumid => "aumid",
    }
}

fn compact_text(value: &str) -> String {
    let mut result = value
        .chars()
        .take(MAX_CANDIDATE_TEXT_CHARS)
        .collect::<String>();
    if value.chars().count() > MAX_CANDIDATE_TEXT_CHARS {
        result.push_str("...");
    }
    result
}

fn compact_window_id(value: &WindowId) -> Value {
    match value {
        WindowId::String(value) => Value::String(compact_text(value)),
        WindowId::Integer(value) => Value::from(*value),
    }
}

fn unique_window(windows: Vec<WindowInfo>, query: Value) -> Result<DriverWindow, ErrorInfo> {
    match windows.len() {
        0 => Err(ErrorInfo {
            code: "window_not_found".into(),
            message: "No window matched the supplied query.".into(),
            recovery: Some("list_windows".into()),
            retryable: false,
            details: [
                ("query".into(), query),
                ("retry_same_query".into(), Value::Bool(false)),
                ("candidate_count".into(), Value::from(0)),
                ("candidates".into(), Value::Array(Vec::new())),
                ("candidates_truncated".into(), Value::Bool(false)),
            ]
            .into_iter()
            .collect(),
        }),
        1 => Ok(driver_window(
            windows.into_iter().next().expect("length checked"),
        )),
        count => Err(ErrorInfo {
            code: "window_ambiguous".into(),
            message: "Multiple windows matched the supplied query.".into(),
            recovery: Some("add_window_query_condition".into()),
            retryable: true,
            details: [(
                "candidates".into(),
                Value::Array(
                    windows
                        .iter()
                        .take(MAX_ERROR_CANDIDATES)
                        .map(|window| {
                            json!({
                                "id": compact_text(&window.id),
                                "app": compact_text(&window.app_id),
                                "title": compact_text(&window.title),
                                "pid": window.process_id
                            })
                        })
                        .collect(),
                ),
            )]
            .into_iter()
            .chain([
                ("query".into(), query),
                ("candidate_count".into(), Value::from(count)),
                (
                    "candidates_truncated".into(),
                    Value::Bool(count > MAX_ERROR_CANDIDATES),
                ),
                ("retry_same_query".into(), Value::Bool(false)),
            ])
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
            bounds: Some(Rect {
                x: f64::from(window.bounds.left),
                y: f64::from(window.bounds.top),
                width: f64::from(window.bounds.width()),
                height: f64::from(window.bounds.height()),
            }),
            dpi: Some(window.dpi),
            visible: Some(window.visible),
            minimized: Some(window.minimized),
            maximized: Some(window.maximized),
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
    requested: &InstalledApp,
    started: bool,
    process_id: Option<u32>,
    windows: Vec<DriverWindow>,
) -> DriverLaunchResponse {
    let pid = windows
        .first()
        .and_then(|window| window.window.pid)
        .or(process_id);
    DriverLaunchResponse {
        app: AppRef {
            id: requested.canonical_id.clone(),
            name: requested.name.clone(),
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
    let app = app.strip_prefix("exe:").unwrap_or(app).to_lowercase();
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

fn uia_observation_error(error: UiTreeError) -> ErrorInfo {
    ErrorInfo {
        code: "uia_observation_provider_failed".into(),
        message: error.to_string(),
        recovery: Some("observe_again".into()),
        retryable: true,
        details: [
            ("capture_attempts".into(), json!(error.capture_attempts)),
            (
                "provider_failures".into(),
                json!(error
                    .failures
                    .iter()
                    .map(|failure| json!({
                        "attempt": failure.attempt,
                        "stage": failure.stage,
                        "message": failure.message,
                        "hresult": failure.hresult,
                    }))
                    .collect::<Vec<_>>()),
            ),
        ]
        .into_iter()
        .collect(),
    }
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
    use adh_protocol::{DisplayRef, DriverGetWindowRequest, DriverPointGuard, Point, Rect};
    use serde_json::json;

    use super::{
        app_matches, app_resolution_error, display_point, integrity_rank, public_display,
        public_element_states, unique_window, validate_display_point,
        validate_point_guard_geometry,
    };
    use adh_windows_bindings::{AppLaunchKind, DisplayInfo, InstalledApp, NativeRect, WindowInfo};

    #[test]
    fn public_element_states_preserve_provider_semantics_without_geometry_states() {
        assert_eq!(
            public_element_states(true, true, true, true),
            ["enabled", "visible", "keyboard_focusable", "focused"]
        );
        assert_eq!(
            public_element_states(false, false, true, false),
            ["keyboard_focusable"]
        );
    }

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
            maximized: false,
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
        assert!(app_matches(&window, r"exe:C:\Windows\System32\notepad.exe"));
    }

    #[test]
    fn zero_and_ambiguous_window_matches_are_structured() {
        assert_eq!(
            unique_window(Vec::new(), json!({"app": "missing"}))
                .unwrap_err()
                .code,
            "window_not_found"
        );
        let many = (0..12)
            .map(|index| window(&format!("hwnd:{index}"), &"A".repeat(300)))
            .collect();
        let ambiguous = unique_window(many, json!({"app": "notepad"})).unwrap_err();
        assert_eq!(ambiguous.code, "window_ambiguous");
        assert_eq!(ambiguous.details["candidate_count"], 12);
        assert_eq!(ambiguous.details["candidates"].as_array().unwrap().len(), 8);
        assert_eq!(ambiguous.details["candidates_truncated"], true);
        assert_eq!(ambiguous.details["retry_same_query"], false);
        assert!(
            ambiguous.details["candidates"][0]["title"]
                .as_str()
                .unwrap()
                .len()
                < 200
        );
        let _ = DriverGetWindowRequest::default();
    }

    #[test]
    fn desktop_points_are_display_local_and_support_negative_virtual_origins() {
        let display = DisplayInfo {
            id: "display:left".into(),
            name: r"\\.\DISPLAY2".into(),
            primary: false,
            bounds: NativeRect {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
            work_area: NativeRect {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040,
            },
            dpi: 144,
            topology_generation: "topology:test".into(),
        };
        let point = Point { x: 170.0, y: 150.0 };
        assert!(validate_display_point(&display, &point).is_ok());
        assert_eq!(display_point(&display, &point), (-1750, 150));
        assert_eq!(public_display(display.clone()).scale, 1.5);
        assert_eq!(
            validate_display_point(&display, &Point { x: 1920.0, y: 0.0 })
                .unwrap_err()
                .code,
            "desktop_point_out_of_bounds"
        );
    }

    #[test]
    fn guarded_point_geometry_rejects_moved_windows_and_out_of_bounds_points() {
        let window = window("hwnd:1", "Downloads");
        let guard = DriverPointGuard {
            snapshot_id: "snapshot:one".into(),
            window_bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 600.0,
            },
            window_dpi: 96,
            screenshot_width: 800,
            screenshot_height: 600,
            display: DisplayRef {
                id: "display:one".into(),
                name: "One".into(),
                primary: true,
                bounds: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1080.0,
                },
                work_area: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1040.0,
                },
                scale: 1.0,
                topology_generation: "topology:one".into(),
            },
        };
        assert!(
            validate_point_guard_geometry(&window, &Point { x: 400.0, y: 300.0 }, &guard,).is_ok()
        );
        assert_eq!(
            validate_point_guard_geometry(&window, &Point { x: 800.0, y: 300.0 }, &guard,)
                .unwrap_err()
                .code,
            "invalid_argument"
        );

        let mut moved = window;
        moved.bounds.left = 10;
        let stale = validate_point_guard_geometry(&moved, &Point { x: 400.0, y: 300.0 }, &guard)
            .unwrap_err();
        assert_eq!(stale.code, "stale_observation");
        assert_eq!(stale.details["reason"], "window_geometry_changed");
    }

    #[test]
    fn app_ambiguity_is_compact_and_forbids_same_query_retry() {
        let candidates = (0..12)
            .map(|index| InstalledApp {
                canonical_id: format!(r"exe:C:\Apps\Editor{index}.exe"),
                name: "x".repeat(300),
                target: format!(r"C:\Apps\Editor{index}.exe"),
                kind: AppLaunchKind::Executable,
            })
            .collect::<Vec<_>>();
        let error = app_resolution_error(
            "app_ambiguous",
            "ambiguous",
            "launch_with_canonical_app_id",
            "Editor",
            &candidates,
            true,
        );
        assert_eq!(error.details["candidate_count"], 12);
        assert_eq!(error.details["candidates"].as_array().unwrap().len(), 8);
        assert_eq!(error.details["candidates_truncated"], true);
        assert_eq!(error.details["retry_same_query"], false);
        assert!(
            error.details["candidates"][0]["name"]
                .as_str()
                .unwrap()
                .len()
                < 200
        );
    }

    #[test]
    fn integrity_order_matches_windows_uipi_order() {
        assert!(integrity_rank("low") < integrity_rank("medium"));
        assert!(integrity_rank("medium") < integrity_rank("high"));
        assert!(integrity_rank("high") < integrity_rank("system"));
    }
}
