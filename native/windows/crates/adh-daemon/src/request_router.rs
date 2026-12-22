use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use adh_protocol::{
    ActionResult, ArtifactType, AttachSessionRequest, CaptureScope, CellRequest, CellResult,
    CellStatus, CloseSessionRequest, CoordinateSpace, DesktopObservation, DisplayRef, DriverAction,
    DriverActionRequest, DriverActionResponse, DriverDesktopDragRequest, DriverDesktopObservation,
    DriverElementTarget, DriverGetDisplayRequest, DriverGetWindowRequest, DriverGlobalKeyRequest,
    DriverLaunchRequest, DriverLaunchResponse, DriverListAppsRequest, DriverListDisplaysRequest,
    DriverListWindowsRequest, DriverObservation, DriverObserveDesktopRequest, DriverObserveRequest,
    DriverWindow, ElementRef, ErrorInfo, LaunchResult, LeaseOwner, Observation, Platform, Point,
    ReleaseSessionLeaseRequest, RequestEnvelope, ResponseEnvelope, ScreenInfo, SessionLeaseRequest,
    StartSessionRequest, VerificationResult, VersionIdentity, WindowId, WindowRef,
    WorkerCapabilityContext, WorkerCellRequest, WorkerChildRequest, WorkerChildResult,
};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::artifact_store::ArtifactStore;
use crate::control_indicator::IndicatorTransition;
use crate::doctor_command::build_doctor_report;
use crate::driver_supervisor::{read_only, DriverStatus, DriverSupervisor};
use crate::event_log_writer::EventLogWriter;
use crate::python_worker_supervisor::PythonWorkerSupervisor;
use crate::snapshot_store::{SnapshotEviction, SnapshotPointGeometry, SnapshotStore};
use crate::{DataRoot, InstallLayout, RuntimeManifest, SessionRegistry};

const DRIVER_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_WORKER_JSON_ARTIFACT_BYTES: usize = 8 * 1024 * 1024;

pub struct DaemonState {
    pub identity: VersionIdentity,
    pub layout: InstallLayout,
    pub data_root: DataRoot,
    pub manifest: RuntimeManifest,
    pub session: adh_windows_bindings::SessionIdentity,
    pub pipe_name: String,
    pub driver: Mutex<DriverSupervisor>,
    pub sessions: SessionRegistry,
    pub python_workers: PythonWorkerSupervisor,
    pub artifacts: ArtifactStore,
    pub snapshots: SnapshotStore,
    pub event_log: EventLogWriter,
    pub control_indicator: crate::control_indicator::ControlIndicator,
    pub shutdown: AtomicBool,
    pub admission: RwLock<()>,
}

pub struct RouteOutcome {
    pub response: ResponseEnvelope,
    pub shutdown: bool,
}

#[derive(Deserialize)]
struct ListWindowsRequest {
    session_id: String,
    app: Option<String>,
}

#[derive(Deserialize)]
struct ListAppsRequest {
    session_id: String,
}

#[derive(Deserialize)]
struct WorkerJsonArtifactRequest {
    session_id: String,
    value: Value,
}

#[derive(Deserialize)]
struct ListDisplaysRequest {
    session_id: String,
}

#[derive(Deserialize)]
struct GetDisplayRequest {
    session_id: String,
    display_id: Option<String>,
    window_id: Option<WindowId>,
    #[serde(default)]
    primary: bool,
}

#[derive(Deserialize)]
struct GetWindowRequest {
    session_id: String,
    window_id: Option<WindowId>,
    app: Option<String>,
    title_contains: Option<String>,
    pid: Option<u32>,
}

#[derive(Deserialize)]
struct LaunchAppRequest {
    session_id: String,
    app: Option<String>,
    aumid: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    wait_for_window_ms: u64,
}

#[derive(Deserialize)]
struct ObserveRequest {
    session_id: String,
    window_id: WindowId,
    include_screenshot: bool,
    include_tree: bool,
    #[serde(default)]
    include_actions: bool,
}

#[derive(Deserialize)]
struct ObserveDesktopRequest {
    session_id: String,
    display: DisplayRef,
}

#[derive(Deserialize)]
struct GlobalKeyRequest {
    session_id: String,
    key: String,
    expected_foreground: Option<WindowRef>,
}

#[derive(Deserialize)]
struct DesktopDragRequest {
    session_id: String,
    display: DisplayRef,
    start: Point,
    end: Point,
}

#[derive(Deserialize)]
struct ArtifactGetRequest {
    artifact_id: String,
}

#[derive(Deserialize)]
struct ActionRequest {
    session_id: String,
    window: WindowRef,
    element: Option<ElementRef>,
    at: Option<Point>,
    point_guard: Option<PointGuardRequest>,
    delivery: String,
    #[serde(default = "default_verify")]
    verify: String,
    text: Option<String>,
    value: Option<String>,
    action: Option<String>,
    key: Option<String>,
    keys: Option<Vec<String>>,
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
    start: Option<Point>,
    end: Option<Point>,
}

#[derive(Deserialize)]
struct PointGuardRequest {
    snapshot_id: String,
    max_age_ms: u64,
}

#[derive(Deserialize)]
struct VerifyRequest {
    session_id: String,
    window: WindowRef,
    condition: Value,
}

fn maintenance_busy() -> ErrorInfo {
    ErrorInfo {
        code: "session_busy".into(),
        message: "ADH has an open session or a request in progress.".into(),
        recovery: Some("defer_maintenance".into()),
        retryable: false,
        details: Default::default(),
    }
}

fn stop_if_idle(
    admission: &RwLock<()>,
    sessions: &SessionRegistry,
    shutdown: &AtomicBool,
    stop_driver: impl FnOnce() -> Result<(), ErrorInfo>,
) -> Result<Value, ErrorInfo> {
    // A status snapshot is advisory. Never queue shutdown behind an active task.
    let _exclusive = admission.try_write().map_err(|_| maintenance_busy())?;
    if shutdown.load(Ordering::Acquire) || sessions.counts()?.0 != 0 {
        return Err(maintenance_busy());
    }
    stop_driver()?;
    shutdown.store(true, Ordering::Release);
    Ok(json!({"stopping": true, "pid": std::process::id()}))
}

fn daemon_status(state: &DaemonState) -> Result<Value, ErrorInfo> {
    let exclusive = state.admission.try_write().ok();
    let (total, busy) = state.sessions.counts()?;
    Ok(json!({
        "adh_version": state.identity.adh_version,
        "runtime_id": state.identity.runtime_id,
        "pid": std::process::id(),
        "pipe_name": state.pipe_name,
        "user_sid": state.session.user_sid,
        "terminal_session_id": state.session.terminal_session_id,
        "capabilities": ["safe_shutdown"],
        "session_count": total,
        "busy_session_count": busy,
        "idle_session_count": total - busy,
        "safe_to_stop": total == 0 && exclusive.is_some()
            && state.python_workers.is_empty().unwrap_or(false)
            && !state.shutdown.load(Ordering::Acquire)
    }))
}

pub fn route(state: &DaemonState, request: RequestEnvelope) -> RouteOutcome {
    if state.control_indicator.stop_requested() || state.shutdown.load(Ordering::Acquire) {
        return outcome(state, &request.id, Err(user_stopped_error()), false);
    }
    let request_identity = VersionIdentity {
        adh_version: request.adh_version.clone(),
        runtime_id: request.runtime_id.clone(),
    };
    if let Err(error) = state.identity.validate_peer(&request_identity) {
        return outcome(
            state,
            &request.id,
            Err(ErrorInfo {
                code: error.code().into(),
                message: error.to_string(),
                recovery: Some("reinstall".into()),
                retryable: false,
                details: Default::default(),
            }),
            false,
        );
    }
    let method = request.method.clone();
    // Retain a shared guard until the request has finished, including
    // session creation, worker startup/teardown and nested worker requests.
    let _request = if matches!(method.as_str(), "daemon.status" | "daemon.stop_if_idle") {
        None
    } else {
        match state.admission.read() {
            Ok(guard) if !state.shutdown.load(Ordering::Acquire) => Some(guard),
            _ => return outcome(state, &request.id, Err(user_stopped_error()), false),
        }
    };
    let result = match method.as_str() {
        "daemon.status" => daemon_status(state),
        "daemon.stop_if_idle" => {
            stop_if_idle(&state.admission, &state.sessions, &state.shutdown, || {
                // A partially failed session close can leave a worker behind.
                if !state.python_workers.is_empty().unwrap_or(false) {
                    return Err(maintenance_busy());
                }
                state.shutdown_driver()
            })
        }
        "doctor" | "windows.status" => {
            let driver = state.driver_status().map_err(|error| error.message);
            let report = build_doctor_report(
                &state.layout,
                &state.data_root,
                &state.manifest,
                &state.session,
                &state.pipe_name,
                driver,
            );
            let probe = &report.platform_details["python_execution"]["worker_probe"];
            if probe["reason"] != "ready" {
                let _ = state.event_log.health(
                    state.session.terminal_session_id,
                    &json!({
                        "event": "worker.probe_error",
                        "adh_version": state.identity.adh_version,
                        "probe": probe,
                    }),
                );
            }
            serde_json::to_value(report).map_err(protocol_error)
        }
        "driver.status" => state
            .driver_status()
            .and_then(|status| serde_json::to_value(status).map_err(protocol_error)),
        "driver.crash_for_test" => state
            .driver
            .lock()
            .map_err(lock_error)
            .and_then(|mut driver| driver.crash_for_test().map_err(driver_error))
            .map(|()| json!({"crashed": true})),
        "session.create" => state
            .sessions
            .create()
            .and_then(|value| serde_json::to_value(value).map_err(protocol_error)),
        "python.session.start" => decode::<StartSessionRequest>(&request.params)
            .and_then(|params| start_python_session(state, params)),
        "python.session.current" => current_python_session(state),
        "python.session.list" => state
            .sessions
            .list()
            .and_then(|value| serde_json::to_value(value).map_err(protocol_error)),
        "python.session.use" => {
            decode::<AttachSessionRequest>(&request.params).and_then(|params| {
                state
                    .sessions
                    .use_as_current_cli(&params.session_id)
                    .and_then(|value| session_status(state, value))
            })
        }
        "python.run" => {
            decode::<CellRequest>(&request.params).and_then(|params| run_python_cell(state, params))
        }
        "python.child" => decode::<WorkerChildRequest>(&request.params)
            .and_then(|params| run_worker_child(state, params)),
        "session.attach" => decode::<AttachSessionRequest>(&request.params).and_then(|params| {
            state
                .sessions
                .attach(&params.session_id)
                .and_then(|value| serde_json::to_value(value).map_err(protocol_error))
        }),
        "session.close" => decode::<CloseSessionRequest>(&request.params)
            .and_then(|params| close_session(state, &params)),
        "session.reset" | "python.session.reset" => decode::<CloseSessionRequest>(&request.params)
            .and_then(|params| reset_python_session(state, &params)),
        "python.session.close" => decode::<CloseSessionRequest>(&request.params)
            .and_then(|params| close_session(state, &params)),
        "session.acquire" => decode::<SessionLeaseRequest>(&request.params).and_then(|params| {
            state
                .sessions
                .acquire(&params.session_id, params.owner)
                .and_then(|value| serde_json::to_value(value).map_err(protocol_error))
        }),
        "session.release" => {
            decode::<ReleaseSessionLeaseRequest>(&request.params).and_then(|params| {
                state
                    .sessions
                    .release(&params.session_id, &params.lease_id)
                    .map(|()| json!({"released": true}))
            })
        }
        "artifact.get" => decode::<ArtifactGetRequest>(&request.params).and_then(|params| {
            cleanup_artifacts(state)?;
            state
                .artifacts
                .get(&params.artifact_id)
                .map_err(artifact_error)?
                .ok_or_else(|| ErrorInfo {
                    code: "artifact_not_found".into(),
                    message: format!("artifact was not found: {}", params.artifact_id),
                    recovery: Some("observe_again".into()),
                    retryable: false,
                    details: [("artifact_id".into(), json!(params.artifact_id))]
                        .into_iter()
                        .collect(),
                })
                .and_then(to_value)
        }),
        "computer.list_windows" => decode::<ListWindowsRequest>(&request.params)
            .and_then(|params| list_windows(state, params, true)),
        "computer.list_apps" => decode::<ListAppsRequest>(&request.params)
            .and_then(|params| list_apps(state, params, true)),
        "computer.list_displays" => decode::<ListDisplaysRequest>(&request.params)
            .and_then(|params| list_displays(state, params, true)),
        "computer.get_display" => decode::<GetDisplayRequest>(&request.params)
            .and_then(|params| get_display(state, params, true)),
        "computer.get_window" => decode::<GetWindowRequest>(&request.params)
            .and_then(|params| get_window(state, params, true)),
        "computer.launch_app" => decode::<LaunchAppRequest>(&request.params)
            .and_then(|params| launch_app(state, params, true)),
        "computer.observe" => decode::<ObserveRequest>(&request.params)
            .and_then(|params| observe(state, params, true)),
        "computer.observe_desktop" => decode::<ObserveDesktopRequest>(&request.params)
            .and_then(|params| observe_desktop(state, params, true)),
        "computer.press_global_key" => decode::<GlobalKeyRequest>(&request.params)
            .and_then(|params| press_global_key(state, params, true)),
        "computer.drag_desktop" => decode::<DesktopDragRequest>(&request.params)
            .and_then(|params| drag_desktop(state, params, true)),
        "computer.focus_window" => decode::<ActionRequest>(&request.params).and_then(|params| {
            action(
                state,
                "focus_window",
                params,
                DriverAction::FocusWindow,
                true,
            )
        }),
        "computer.click" => decode::<ActionRequest>(&request.params)
            .and_then(|params| action(state, "click", params, DriverAction::Click, true)),
        "computer.double_click" => decode::<ActionRequest>(&request.params).and_then(|params| {
            action(
                state,
                "double_click",
                params,
                DriverAction::DoubleClick,
                true,
            )
        }),
        "computer.hover" => decode::<ActionRequest>(&request.params)
            .and_then(|params| action(state, "hover", params, DriverAction::Hover, true)),
        "computer.perform_secondary" => {
            decode::<ActionRequest>(&request.params).and_then(|params| {
                let requested = params
                    .action
                    .clone()
                    .ok_or_else(|| invalid_argument("action is required"))?;
                action(
                    state,
                    "perform_secondary",
                    params,
                    DriverAction::PerformSecondary { action: requested },
                    true,
                )
            })
        }
        "computer.type_text" => decode::<ActionRequest>(&request.params).and_then(|params| {
            let text = params
                .text
                .clone()
                .ok_or_else(|| invalid_argument("text is required"))?;
            action(
                state,
                "type_text",
                params,
                DriverAction::TypeText { text },
                true,
            )
        }),
        "computer.set_value" => decode::<ActionRequest>(&request.params).and_then(|params| {
            let value = params
                .value
                .clone()
                .ok_or_else(|| invalid_argument("value is required"))?;
            action(
                state,
                "set_value",
                params,
                DriverAction::SetValue { value },
                true,
            )
        }),
        "computer.press_key" => decode::<ActionRequest>(&request.params).and_then(|params| {
            let action_value = DriverAction::PressKey {
                key: params.key.clone(),
                keys: params.keys.clone(),
            };
            action(state, "press_key", params, action_value, true)
        }),
        "computer.scroll" => decode::<ActionRequest>(&request.params).and_then(|params| {
            let action_value = DriverAction::Scroll {
                dx: params.dx,
                dy: params.dy,
            };
            action(state, "scroll", params, action_value, true)
        }),
        "computer.drag" => decode::<ActionRequest>(&request.params).and_then(|params| {
            let start = params
                .start
                .ok_or_else(|| invalid_argument("start is required"))?;
            let end = params
                .end
                .ok_or_else(|| invalid_argument("end is required"))?;
            action(
                state,
                "drag",
                params,
                DriverAction::Drag { start, end },
                true,
            )
        }),
        "computer.verify" => decode::<VerifyRequest>(&request.params)
            .and_then(|params| verify_condition(state, params, true)),
        "daemon.shutdown" => {
            state.python_workers.terminate_all();
            state.shutdown_driver().map(|()| json!({"stopping": true}))
        }
        _ => Err(ErrorInfo {
            code: "invalid_argument".into(),
            message: format!("Unknown daemon method {method}."),
            recovery: None,
            retryable: false,
            details: [("method".into(), method.clone().into())]
                .into_iter()
                .collect(),
        }),
    };
    let shutdown =
        matches!(method.as_str(), "daemon.shutdown" | "daemon.stop_if_idle") && result.is_ok();
    if shutdown {
        state.shutdown.store(true, Ordering::Release);
    }
    let _ = state.event_log.append(&json!({
        "adh_version": state.identity.adh_version,
        "runtime_id": state.identity.runtime_id,
        "event": "daemon.request",
        "method": method,
        "request_id": request.id,
        "ok": result.is_ok()
    }));
    outcome(state, &request.id, result, shutdown)
}

fn worker_supervisor_error(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "worker_crashed".into(),
        message: error.to_string(),
        recovery: Some("reset_session".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn start_python_session(
    state: &DaemonState,
    request: StartSessionRequest,
) -> Result<Value, ErrorInfo> {
    let info = state.sessions.create()?;
    if let Err(error) = ensure_worker(state, &info) {
        let _ = state.sessions.close(&info.session_id);
        return Err(error);
    }
    if request.set_current {
        state.sessions.use_as_current_cli(&info.session_id)?;
    }
    session_status(state, info)
}

fn current_python_session(state: &DaemonState) -> Result<Value, ErrorInfo> {
    match state.sessions.current_cli()? {
        Some(info) => session_status(state, info),
        None => Ok(json!({"current": null})),
    }
}

fn session_status(
    state: &DaemonState,
    info: adh_protocol::SessionInfo,
) -> Result<Value, ErrorInfo> {
    let worker_pid = state
        .python_workers
        .pid(&info.session_id)
        .map_err(worker_supervisor_error)?;
    Ok(json!({
        "session_id": info.session_id,
        "platform": info.platform,
        "worker_generation": info.worker_generation,
        "worker_pid": worker_pid,
        "status": info.status,
        "started_at": info.started_at,
    }))
}

fn ensure_worker(state: &DaemonState, info: &adh_protocol::SessionInfo) -> Result<(), ErrorInfo> {
    if state.control_indicator.stop_requested() || state.shutdown.load(Ordering::Acquire) {
        return Err(user_stopped_error());
    }
    if state
        .python_workers
        .generation(&info.session_id)
        .map_err(worker_supervisor_error)?
        .is_some()
    {
        return Ok(());
    }
    let generation = info.worker_generation.unwrap_or(1);
    let started = Instant::now();
    let pid = state
        .python_workers
        .spawn(
            &info.session_id,
            generation,
            &state.session.user_sid,
            &state.pipe_name,
        )
        .map_err(|e| {
            let reason = match e.kind() {
                std::io::ErrorKind::TimedOut => "handshake_timeout",
                std::io::ErrorKind::NotFound => "file_missing",
                std::io::ErrorKind::PermissionDenied => "access_denied",
                _ => "startup_failed",
            };
            let _ = state.event_log.health(
                state.session.terminal_session_id,
                &json!({
                    "event": "worker.start_error",
                    "adh_version": state.identity.adh_version,
                    "reason": reason,
                    "os_error": e.raw_os_error(),
                    "elapsed_ms": duration_ms(started),
                }),
            );
            let mut error = worker_supervisor_error(e);
            error.details.insert("reason".into(), json!(reason));
            error
        })?;
    state.sessions.bind_worker(&info.session_id, pid)?;
    Ok(())
}

fn resolve_python_session(
    state: &DaemonState,
    requested: Option<&str>,
) -> Result<adh_protocol::SessionInfo, ErrorInfo> {
    let info = if let Some(session_id) = requested {
        state.sessions.attach(session_id)?
    } else if let Some(current) = state.sessions.current_cli()? {
        current
    } else {
        let info = state.sessions.create()?;
        state.sessions.use_as_current_cli(&info.session_id)?;
        info
    };
    if let Err(error) = ensure_worker(state, &info) {
        if requested.is_none() {
            let _ = state.sessions.close(&info.session_id);
        }
        return Err(error);
    }
    Ok(info)
}

fn run_python_cell(state: &DaemonState, mut request: CellRequest) -> Result<Value, ErrorInfo> {
    let info = resolve_python_session(state, request.session_id.as_deref())?;
    state
        .control_indicator
        .touch(&info.session_id)
        .map_err(control_indicator_error)?;
    request.session_id = Some(info.session_id.clone());
    let lease = state.sessions.begin_cell(&info.session_id)?;
    let worker_request = WorkerCellRequest {
        request: request.clone(),
        capability: WorkerCapabilityContext {
            session_id: info.session_id.clone(),
            worker_generation: lease.worker_generation,
            cell_id: lease.cell_id.clone(),
            capability_token: lease.capability.token.clone(),
        },
    };
    let started = Instant::now();
    let cell_start_event_id = state
        .event_log
        .append_with_id(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": "python.cell.start",
            "kind": "python.cell.start",
            "execution_id": lease.cell_id,
            "session_id": info.session_id,
            "worker_generation": lease.worker_generation,
            "cell_id": lease.cell_id,
            "actor": "agent_python",
            "entry_adapter": request.entry_adapter,
            "source_redacted": true,
            "source_length": request.code.len(),
            "timeout_ms": request.timeout_ms,
        }))
        .map_err(event_error)?;
    state
        .sessions
        .record_cell_start(&lease, cell_start_event_id.clone(), request.entry_adapter)?;

    match state.python_workers.execute(
        &info.session_id,
        &worker_request,
        Duration::from_millis(request.timeout_ms),
    ) {
        Ok(mut result) => {
            if state.control_indicator.stop_requested() {
                result.status = CellStatus::Error;
                result.error = Some(user_stopped_error());
            }
            if result.session_id != info.session_id
                || result.worker_generation != lease.worker_generation
                || result.cell_id != lease.cell_id
            {
                let worker_pid = state.sessions.worker_pid(&info.session_id)?;
                let _ = state.python_workers.terminate(&info.session_id);
                if let Some(pid) = worker_pid {
                    let _ = state.sessions.worker_exited(&info.session_id, pid);
                }
                return Err(protocol_contract_error(
                    "worker CellResult identity did not match the active cell lease",
                ));
            }
            let progress = state.sessions.cell_progress(&lease)?;
            result.completed_action_count = progress.completed_action_count;
            result.has_side_effects = progress.completed_action_count > 0;
            result.partial_effects = result.status != CellStatus::Ok && result.has_side_effects;
            result.child_event_ids = progress.child_event_ids;
            state.sessions.finish_cell(&lease)?;
            state
                .event_log
                .append(&json!({
                    "adh_version": state.identity.adh_version,
                    "runtime_id": state.identity.runtime_id,
                    "event": if result.status == CellStatus::Ok { "python.cell.end" } else { "python.cell.error" },
                    "kind": if result.status == CellStatus::Ok { "python.cell.end" } else { "python.cell.error" },
                    "execution_id": result.cell_id,
                    "session_id": info.session_id,
                    "worker_generation": result.worker_generation,
                    "cell_id": result.cell_id,
                    "parent_event_id": cell_start_event_id,
                    "actor": "agent_python",
                    "entry_adapter": result.entry_adapter,
                    "status": result.status,
                    "completed_action_count": result.completed_action_count,
                    "has_side_effects": result.has_side_effects,
                    "partial_effects": result.partial_effects,
                    "child_event_ids": result.child_event_ids,
                    "error": result.error,
                    "duration_ms": result.duration_ms,
                    "source_redacted": true,
                }))
                .map_err(event_error)?;
            to_value(result)
        }
        Err(error) => {
            let stopped = state.control_indicator.stop_requested();
            let timed_out = !stopped && error.kind() == std::io::ErrorKind::TimedOut;
            let progress = state.sessions.cell_progress(&lease).unwrap_or_default();
            let worker_pid = state.sessions.worker_pid(&info.session_id)?;
            let _ = state.python_workers.terminate(&info.session_id);
            if let Some(pid) = worker_pid {
                let _ = state.sessions.worker_exited(&info.session_id, pid);
            }
            if !stopped && !state.shutdown.load(Ordering::Acquire) {
                let refreshed = state.sessions.attach(&info.session_id)?;
                let _ = ensure_worker(state, &refreshed);
            }
            let result = CellResult {
                adh_version: state.identity.adh_version.clone(),
                runtime_id: state.identity.runtime_id.clone(),
                entry_adapter: request.entry_adapter,
                session_id: info.session_id.clone(),
                worker_generation: lease.worker_generation,
                cell_id: lease.cell_id.clone(),
                status: if timed_out {
                    CellStatus::Timeout
                } else {
                    CellStatus::Error
                },
                completed_action_count: progress.completed_action_count,
                has_side_effects: progress.completed_action_count > 0,
                partial_effects: progress.completed_action_count > 0,
                emitted: Vec::new(),
                emitted_truncated: false,
                emitted_bytes: 2,
                emitted_original_bytes: 2,
                emitted_dropped_count: 0,
                emitted_duplicate_count: 0,
                emitted_limit_bytes: 32 * 1024,
                emitted_preview: None,
                emitted_overflow_artifact_id: None,
                emitted_overflow_artifact_error: None,
                stdout: String::new(),
                stderr: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                child_event_ids: progress.child_event_ids,
                artifacts: Vec::new(),
                duration_ms: duration_ms(started),
                error: Some(if stopped {
                    user_stopped_error()
                } else {
                    ErrorInfo {
                        code: if timed_out {
                            "timeout"
                        } else {
                            "worker_crashed"
                        }
                        .into(),
                        message: error.to_string(),
                        recovery: Some("reset_session".into()),
                        retryable: true,
                        details: Default::default(),
                    }
                }),
            };
            state
                .event_log
                .append(&json!({
                    "adh_version": state.identity.adh_version,
                    "runtime_id": state.identity.runtime_id,
                    "event": if timed_out { "python.cell.timeout" } else { "python.cell.error" },
                    "kind": if timed_out { "python.cell.timeout" } else { "python.cell.error" },
                    "execution_id": result.cell_id,
                    "session_id": info.session_id,
                    "worker_generation": result.worker_generation,
                    "cell_id": lease.cell_id,
                    "parent_event_id": cell_start_event_id,
                    "actor": "agent_python",
                    "entry_adapter": result.entry_adapter,
                    "status": result.status,
                    "completed_action_count": result.completed_action_count,
                    "has_side_effects": result.has_side_effects,
                    "partial_effects": result.partial_effects,
                    "child_event_ids": result.child_event_ids,
                    "error": result.error,
                    "duration_ms": result.duration_ms,
                    "source_redacted": true,
                }))
                .map_err(event_error)?;
            to_value(result)
        }
    }
}

fn run_worker_child(state: &DaemonState, request: WorkerChildRequest) -> Result<Value, ErrorInfo> {
    state.sessions.validate_child(
        &request.capability_token,
        &request.session_id,
        request.worker_generation,
        &request.cell_id,
    )?;
    let is_action = matches!(
        request.method.as_str(),
        "computer.launch_app"
            | "computer.focus_window"
            | "computer.click"
            | "computer.double_click"
            | "computer.hover"
            | "computer.perform_secondary"
            | "computer.type_text"
            | "computer.set_value"
            | "computer.press_key"
            | "computer.press_global_key"
            | "computer.scroll"
            | "computer.drag"
            | "computer.drag_desktop"
    );
    let context = state
        .sessions
        .active_cell_event_context(&request.session_id)?;
    let result = dispatch_worker_child(state, &request);
    let event_id = state
        .event_log
        .append_with_id(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": if result.is_ok() { "python.child.end" } else { "python.child.error" },
            "kind": if result.is_ok() { "python.child.end" } else { "python.child.error" },
            "execution_id": request.cell_id,
            "session_id": request.session_id,
            "worker_generation": request.worker_generation,
            "cell_id": request.cell_id,
            "parent_event_id": context.as_ref().and_then(|value| value.start_event_id.clone()),
            "actor": "agent_python",
            "entry_adapter": context.as_ref().and_then(|value| value.entry_adapter),
            "method": request.method,
            "is_action": is_action,
            "ok": result.is_ok(),
            "error": result.as_ref().err(),
        }))
        .map_err(event_error)?;
    state.sessions.record_child(
        &request.session_id,
        request.worker_generation,
        &request.cell_id,
        event_id.clone(),
        is_action && result.is_ok(),
    )?;
    let response = match result {
        Ok(value) => WorkerChildResult {
            id: request.id,
            ok: true,
            result: value,
            error: None,
            event_id: Some(event_id),
            is_action,
        },
        Err(error) => WorkerChildResult {
            id: request.id,
            ok: false,
            result: Value::Null,
            error: Some(error),
            event_id: Some(event_id),
            is_action,
        },
    };
    to_value(response)
}

fn dispatch_worker_child(
    state: &DaemonState,
    request: &WorkerChildRequest,
) -> Result<Value, ErrorInfo> {
    let mut params = request
        .params
        .as_object()
        .cloned()
        .ok_or_else(|| invalid_argument("worker child params must be an object"))?;
    params.insert(
        "session_id".into(),
        Value::String(request.session_id.clone()),
    );
    let params = Value::Object(params);
    match request.method.as_str() {
        "computer.list_windows" => decode::<ListWindowsRequest>(&params)
            .and_then(|value| list_windows(state, value, false)),
        "computer.list_apps" => {
            decode::<ListAppsRequest>(&params).and_then(|value| list_apps(state, value, false))
        }
        "computer.get_window" => {
            decode::<GetWindowRequest>(&params).and_then(|value| get_window(state, value, false))
        }
        "computer.launch_app" => {
            decode::<LaunchAppRequest>(&params).and_then(|value| launch_app(state, value, false))
        }
        "computer.observe" => {
            decode::<ObserveRequest>(&params).and_then(|value| observe(state, value, false))
        }
        "computer.focus_window" => decode::<ActionRequest>(&params).and_then(|value| {
            action(
                state,
                "focus_window",
                value,
                DriverAction::FocusWindow,
                false,
            )
        }),
        "computer.click" => decode::<ActionRequest>(&params)
            .and_then(|value| action(state, "click", value, DriverAction::Click, false)),
        "computer.double_click" => decode::<ActionRequest>(&params).and_then(|value| {
            action(
                state,
                "double_click",
                value,
                DriverAction::DoubleClick,
                false,
            )
        }),
        "computer.hover" => decode::<ActionRequest>(&params)
            .and_then(|value| action(state, "hover", value, DriverAction::Hover, false)),
        "computer.perform_secondary" => decode::<ActionRequest>(&params).and_then(|value| {
            let requested = value
                .action
                .clone()
                .ok_or_else(|| invalid_argument("action is required"))?;
            action(
                state,
                "perform_secondary",
                value,
                DriverAction::PerformSecondary { action: requested },
                false,
            )
        }),
        "computer.type_text" => decode::<ActionRequest>(&params).and_then(|value| {
            let text = value
                .text
                .clone()
                .ok_or_else(|| invalid_argument("text is required"))?;
            action(
                state,
                "type_text",
                value,
                DriverAction::TypeText { text },
                false,
            )
        }),
        "computer.set_value" => decode::<ActionRequest>(&params).and_then(|value| {
            let replacement = value
                .value
                .clone()
                .ok_or_else(|| invalid_argument("value is required"))?;
            action(
                state,
                "set_value",
                value,
                DriverAction::SetValue { value: replacement },
                false,
            )
        }),
        "computer.press_key" => decode::<ActionRequest>(&params).and_then(|value| {
            let action_value = DriverAction::PressKey {
                key: value.key.clone(),
                keys: value.keys.clone(),
            };
            action(state, "press_key", value, action_value, false)
        }),
        "computer.scroll" => decode::<ActionRequest>(&params).and_then(|value| {
            let action_value = DriverAction::Scroll {
                dx: value.dx,
                dy: value.dy,
            };
            action(state, "scroll", value, action_value, false)
        }),
        "computer.drag" => decode::<ActionRequest>(&params).and_then(|value| {
            let start = value
                .start
                .ok_or_else(|| invalid_argument("start is required"))?;
            let end = value
                .end
                .ok_or_else(|| invalid_argument("end is required"))?;
            action(
                state,
                "drag",
                value,
                DriverAction::Drag { start, end },
                false,
            )
        }),
        "computer.verify" => {
            decode::<VerifyRequest>(&params).and_then(|value| verify_condition(state, value, false))
        }
        "computer.list_displays" => decode::<ListDisplaysRequest>(&params)
            .and_then(|value| list_displays(state, value, false)),
        "computer.get_display" => {
            decode::<GetDisplayRequest>(&params).and_then(|value| get_display(state, value, false))
        }
        "computer.observe_desktop" => decode::<ObserveDesktopRequest>(&params)
            .and_then(|value| observe_desktop(state, value, false)),
        "computer.press_global_key" => decode::<GlobalKeyRequest>(&params)
            .and_then(|value| press_global_key(state, value, false)),
        "computer.drag_desktop" => decode::<DesktopDragRequest>(&params)
            .and_then(|value| drag_desktop(state, value, false)),
        "artifact.write_worker_json" => decode::<WorkerJsonArtifactRequest>(&params)
            .and_then(|value| write_worker_json_artifact(state, value)),
        _ => Err(invalid_argument(
            "worker child method must be a ready computer.* method or private artifact writer",
        )),
    }
}

fn write_worker_json_artifact(
    state: &DaemonState,
    request: WorkerJsonArtifactRequest,
) -> Result<Value, ErrorInfo> {
    let _ = request.session_id;
    let payload = serde_json::to_vec(&request.value).map_err(protocol_error)?;
    if payload.len() > MAX_WORKER_JSON_ARTIFACT_BYTES {
        return Err(invalid_argument(
            "worker emitted JSON artifact exceeds the 8 MiB limit",
        ));
    }
    let artifact = state
        .artifacts
        .write_atomic(
            "json",
            &payload,
            ArtifactType::File,
            Some("application/json".into()),
            false,
        )
        .map_err(artifact_error)?;
    append_artifact_event(state, "artifact.created", &artifact)?;
    Ok(json!({"artifacts": [artifact]}))
}

fn list_windows(
    state: &DaemonState,
    request: ListWindowsRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let params = to_value(DriverListWindowsRequest { app: request.app })?;
        let result = state.driver_request("computer.list_windows", params)?;
        let windows: Vec<DriverWindow> = from_value(result)?;
        to_value(
            windows
                .into_iter()
                .map(|window| window.window)
                .collect::<Vec<_>>(),
        )
    })
}

fn list_apps(
    state: &DaemonState,
    request: ListAppsRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let params = to_value(DriverListAppsRequest {})?;
        state.driver_request("computer.list_apps", params)
    })
}

fn list_displays(
    state: &DaemonState,
    request: ListDisplaysRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        state.driver_request(
            "computer.list_displays",
            to_value(DriverListDisplaysRequest {})?,
        )
    })
}

fn get_display(
    state: &DaemonState,
    request: GetDisplayRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    let window_id = request.window_id.map(windows_window_id).transpose()?;
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        state.driver_request(
            "computer.get_display",
            to_value(DriverGetDisplayRequest {
                display_id: request.display_id,
                window_id,
                primary: request.primary,
            })?,
        )
    })
}

fn get_window(
    state: &DaemonState,
    request: GetWindowRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let params = to_value(DriverGetWindowRequest {
            window_id: request.window_id,
            app: request.app,
            title_contains: request.title_contains,
            pid: request.pid,
        })?;
        let result = state.driver_request("computer.get_window", params)?;
        let window: DriverWindow = from_value(result)?;
        to_value(window.window)
    })
}

fn launch_app(
    state: &DaemonState,
    request: LaunchAppRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let started = Instant::now();
        let path = if request.aumid.is_some() {
            "windows.shell.activate_application"
        } else {
            "windows.app.resolve"
        };
        let input = json!({
            "app": request.app,
            "aumid": request.aumid,
            "args_count": request.args.len(),
            "args_redacted": !request.args.is_empty(),
            "wait_for_window_ms": request.wait_for_window_ms,
        });
        let action_event_id = append_action_event(
            state,
            "action.start",
            &request.session_id,
            "launch_app",
            None,
            json!({"method": "launch_app", "input": input}),
        )?;
        let result: Result<(LaunchResult, bool, usize), ErrorInfo> = (|| {
            let params = to_value(DriverLaunchRequest {
                app: request.app.clone(),
                aumid: request.aumid.clone(),
                args: request.args.clone(),
                wait_for_window_ms: request.wait_for_window_ms,
            })?;
            let result = state.driver_request("computer.launch_app", params)?;
            let result: DriverLaunchResponse = from_value(result)?;
            let verified = request.wait_for_window_ms == 0 || !result.windows.is_empty();
            let window_count = result.windows.len();
            let public = LaunchResult {
                app: result.app,
                started: result.started,
                windows: result
                    .windows
                    .into_iter()
                    .map(|window| window.window)
                    .collect(),
            };
            Ok((public, verified, window_count))
        })();
        match result {
            Ok((public, verified, window_count)) => {
                let action_path = if public.app.id.starts_with("aumid:") {
                    "windows.shell.activate_application"
                } else {
                    "windows.process.create"
                };
                append_action_event(
                    state,
                    "action.end",
                    &request.session_id,
                    "launch_app",
                    Some(&action_event_id),
                    json!({
                        "method": "launch_app",
                        "input": input,
                        "dispatch": {
                            "attempted_paths": [path, action_path],
                            "rejected_paths": [],
                            "action_path": action_path,
                            "fallback_used": false,
                        },
                        "outcome": {
                            "ok": true,
                            "verified": verified,
                            "window_count": window_count,
                        },
                        "duration_ms": duration_ms(started),
                    }),
                )?;
                to_value(public)
            }
            Err(error) => {
                append_action_event(
                    state,
                    "action.error",
                    &request.session_id,
                    "launch_app",
                    Some(&action_event_id),
                    json!({
                        "method": "launch_app",
                        "input": input,
                        "error": {
                            "code": error.code,
                            "message": error.message,
                            "recovery": error.recovery,
                            "retryable": error.retryable,
                            "details": error.details,
                        },
                        "outcome": {"ok": false},
                        "duration_ms": duration_ms(started),
                    }),
                )?;
                Err(error)
            }
        }
    })
}

fn observe(state: &DaemonState, request: ObserveRequest, lease: bool) -> Result<Value, ErrorInfo> {
    if request.include_actions && !request.include_tree {
        return Err(invalid_argument(
            "include_actions requires include_tree=true",
        ));
    }
    let window_id = windows_window_id(request.window_id)?;
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        cleanup_artifacts(state)?;
        let screenshot = if request.include_screenshot {
            Some(state.artifacts.allocate("png").map_err(artifact_error)?)
        } else {
            None
        };
        let params = to_value(DriverObserveRequest {
            window_id: window_id.clone(),
            include_screenshot: request.include_screenshot,
            include_tree: request.include_tree,
            include_actions: request.include_actions,
            screenshot_path: screenshot
                .as_ref()
                .map(|(_, path)| path.to_string_lossy().into_owned()),
        })?;
        let result = match state.driver_request("computer.observe", params) {
            Ok(result) => result,
            Err(error) => {
                if let Some((_, path)) = &screenshot {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        };
        let observed: DriverObservation = from_value(result)?;
        persist_observation(state, &request.session_id, window_id, observed, screenshot)
    })
}

fn observe_desktop(
    state: &DaemonState,
    request: ObserveDesktopRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        cleanup_artifacts(state)?;
        let (id, path) = state.artifacts.allocate("png").map_err(artifact_error)?;
        let params = to_value(DriverObserveDesktopRequest {
            display: request.display.clone(),
            screenshot_path: path.to_string_lossy().into_owned(),
        })?;
        let result = match state.driver_request("computer.observe_desktop", params) {
            Ok(result) => result,
            Err(error) => {
                let _ = fs::remove_file(&path);
                return Err(error);
            }
        };
        let observed: DriverDesktopObservation = from_value(result)?;
        if path.to_string_lossy() != observed.capture.path {
            return Err(protocol_contract_error(
                "driver returned a desktop screenshot path other than the daemon allocation",
            ));
        }
        let artifact = state
            .artifacts
            .register_existing(
                id,
                path,
                ArtifactType::Image,
                Some(observed.capture.media_type.clone()),
                false,
            )
            .map_err(artifact_error)?;
        append_artifact_event(state, "artifact.created", &artifact)?;
        let display_key = format!("display:{}", observed.display.id);
        let (snapshot_id, evictions) = state.snapshots.insert(
            &request.session_id,
            display_key,
            Value::Array(Vec::new()),
            vec![artifact.clone()],
        )?;
        append_evictions(state, &evictions)?;
        let observation = DesktopObservation {
            session_id: request.session_id.clone(),
            snapshot_id: snapshot_id.clone(),
            platform: Platform::Windows,
            display: observed.display.clone(),
            capture_scope: CaptureScope::Display,
            foreground_window: observed
                .foreground_window
                .as_ref()
                .map(|window| window.window.clone()),
            screen: ScreenInfo {
                coordinate_space: CoordinateSpace::DisplayScreenshot,
                width: observed.capture.width,
                height: observed.capture.height,
                scale: observed.display.scale,
                window_origin: None,
                display_origin: Some(Point {
                    x: observed.display.bounds.x,
                    y: observed.display.bounds.y,
                }),
            },
            artifacts: vec![artifact],
        };
        let context = state
            .sessions
            .active_cell_event_context(&request.session_id)?;
        state
            .event_log
            .append(&json!({
                "adh_version": state.identity.adh_version,
                "runtime_id": state.identity.runtime_id,
                "event": "observe.desktop",
                "kind": "observe.desktop",
                "execution_id": context.as_ref().map(|value| &value.cell_id),
                "session_id": request.session_id,
                "cell_id": context.as_ref().map(|value| &value.cell_id),
                "parent_event_id": context.as_ref().and_then(|value| value.start_event_id.clone()),
                "actor": "agent_python",
                "entry_adapter": context.as_ref().and_then(|value| value.entry_adapter),
                "snapshot_id": snapshot_id,
                "capture_scope": observation.capture_scope,
                "display_id": observed.display.id,
                "topology_generation": observed.display.topology_generation,
                "foreground_window": observation.foreground_window,
                "artifacts": observation.artifacts.clone(),
            }))
            .map_err(event_error)?;
        to_value(observation)
    })
}

fn press_global_key(
    state: &DaemonState,
    request: GlobalKeyRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    let expected_foreground_window_id = request
        .expected_foreground
        .map(|window| windows_window_id(window.id))
        .transpose()?;
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let started = Instant::now();
        let action_event_id = append_action_event(
            state,
            "action.start",
            &request.session_id,
            "press_global_key",
            None,
            json!({"method": "press_global_key", "input": {"key": request.key.clone()}}),
        )?;
        let result = state.driver_request(
            "computer.press_global_key",
            to_value(DriverGlobalKeyRequest {
                key: request.key,
                expected_foreground_window_id,
            })?,
        );
        finish_desktop_action_event(
            state,
            &request.session_id,
            "press_global_key",
            &action_event_id,
            started,
            result,
        )
    })
}

fn drag_desktop(
    state: &DaemonState,
    request: DesktopDragRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let started = Instant::now();
        let action_event_id = append_action_event(
            state,
            "action.start",
            &request.session_id,
            "drag_desktop",
            None,
            json!({
                "method": "drag_desktop",
                "input": {
                    "display_id": request.display.id.clone(),
                    "topology_generation": request.display.topology_generation.clone(),
                    "start": request.start,
                    "end": request.end,
                }
            }),
        )?;
        let result = state.driver_request(
            "computer.drag_desktop",
            to_value(DriverDesktopDragRequest {
                display: request.display,
                start: request.start,
                end: request.end,
            })?,
        );
        finish_desktop_action_event(
            state,
            &request.session_id,
            "drag_desktop",
            &action_event_id,
            started,
            result,
        )
    })
}

fn finish_desktop_action_event(
    state: &DaemonState,
    session_id: &str,
    method: &str,
    action_event_id: &str,
    started: Instant,
    result: Result<Value, ErrorInfo>,
) -> Result<Value, ErrorInfo> {
    match result {
        Ok(value) => {
            let response: DriverActionResponse = from_value(value)?;
            append_action_event(
                state,
                "action.end",
                session_id,
                method,
                Some(action_event_id),
                json!({
                    "method": method,
                    "dispatch": {
                        "attempted_paths": response.attempted_paths,
                        "rejected_paths": response.rejected_paths,
                        "action_path": response.action_path,
                        "fallback_used": response.fallback_used,
                    },
                    "outcome": {"ok": true, "verified": response.verified},
                    "duration_ms": duration_ms(started),
                }),
            )?;
            to_value(ActionResult { ok: true })
        }
        Err(error) => {
            append_action_event(
                state,
                "action.error",
                session_id,
                method,
                Some(action_event_id),
                json!({
                    "method": method,
                    "error": {
                        "code": error.code,
                        "message": error.message,
                        "recovery": error.recovery,
                        "retryable": error.retryable,
                        "details": error.details,
                    },
                    "outcome": {"ok": false},
                    "duration_ms": duration_ms(started),
                }),
            )?;
            Err(error)
        }
    }
}

fn persist_observation(
    state: &DaemonState,
    session_id: &str,
    window_id: String,
    observed: DriverObservation,
    screenshot: Option<(String, std::path::PathBuf)>,
) -> Result<Value, ErrorInfo> {
    let mut artifacts = Vec::new();
    let capture = match (observed.capture, screenshot) {
        (Some(capture), Some((id, path))) => {
            if path.to_string_lossy() != capture.path {
                return Err(protocol_contract_error(
                    "driver returned a screenshot path other than the daemon allocation",
                ));
            }
            let artifact = state
                .artifacts
                .register_existing(
                    id,
                    path,
                    ArtifactType::Image,
                    Some(capture.media_type.clone()),
                    false,
                )
                .map_err(artifact_error)?;
            append_artifact_event(state, "artifact.created", &artifact)?;
            artifacts.push(artifact);
            Some(capture)
        }
        (None, None) => None,
        _ => {
            return Err(protocol_contract_error(
                "driver screenshot result did not match the requested include flag",
            ));
        }
    };
    let (
        tree,
        elements,
        full_elements,
        raw_node_count,
        text_truncated,
        structure_stable,
        capture_attempts,
        capture_failures,
    ) = if let Some(tree) = observed.tree {
        let payload = serde_json::to_vec(&json!({
            "window": observed.window.window,
            "elements": tree.full_elements,
            "raw_node_count": tree.raw_node_count,
            "text_truncated": tree.text_truncated,
            "structure_stable": tree.structure_stable,
            "capture_attempts": tree.capture_attempts,
            "capture_failures": tree.capture_failures,
        }))
        .map_err(protocol_error)?;
        let artifact = state
            .artifacts
            .write_atomic(
                "json",
                &payload,
                ArtifactType::Tree,
                Some("application/json".into()),
                tree.text_truncated,
            )
            .map_err(artifact_error)?;
        append_artifact_event(state, "artifact.created", &artifact)?;
        artifacts.push(artifact);
        (
            Some(tree.compact_text),
            tree.elements,
            tree.full_elements,
            tree.raw_node_count,
            tree.text_truncated,
            Some(tree.structure_stable),
            tree.capture_attempts,
            tree.capture_failures,
        )
    } else {
        (
            None,
            Vec::new(),
            Value::Array(Vec::new()),
            0,
            false,
            None,
            0,
            Vec::new(),
        )
    };
    let element_count = u64::try_from(elements.len()).unwrap_or(u64::MAX);
    let point_geometry = capture.as_ref().map(|capture| SnapshotPointGeometry {
        window_bounds: observed.window.bounds,
        window_dpi: observed.window.dpi,
        screenshot_width: capture.width,
        screenshot_height: capture.height,
        display: observed.display.clone(),
    });
    let (snapshot_id, evictions) = state.snapshots.insert_with_point_geometry(
        session_id,
        window_id,
        full_elements,
        artifacts.clone(),
        point_geometry,
    )?;
    append_evictions(state, &evictions)?;
    let screen = capture.as_ref().map(|capture| ScreenInfo {
        coordinate_space: CoordinateSpace::WindowScreenshot,
        width: capture.width,
        height: capture.height,
        scale: f64::from(observed.window.dpi) / 96.0,
        window_origin: Some(Point {
            x: observed.window.bounds.x,
            y: observed.window.bounds.y,
        }),
        display_origin: None,
    });
    let event_window = json!({
        "app": observed.window.window.app,
        "id": observed.window.window.id,
        "pid": observed.window.window.pid,
        "bounds": observed.window.bounds,
    });
    let observation = Observation {
        session_id: session_id.to_owned(),
        snapshot_id: snapshot_id.clone(),
        platform: Platform::Windows,
        window: observed.window.window,
        screen,
        tree,
        elements,
        element_count,
        raw_node_count,
        text_truncated,
        structure_stable,
        capture_attempts,
        capture_scope: CaptureScope::Window,
        capture_failures,
        artifacts: artifacts.clone(),
    };
    let context = state.sessions.active_cell_event_context(session_id)?;
    state
        .event_log
        .append(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": "observe",
            "kind": "observe",
            "execution_id": context.as_ref().map(|value| &value.cell_id),
            "session_id": session_id,
            "cell_id": context.as_ref().map(|value| &value.cell_id),
            "parent_event_id": context.as_ref().and_then(|value| value.start_event_id.clone()),
            "actor": "agent_python",
            "entry_adapter": context.as_ref().and_then(|value| value.entry_adapter),
            "snapshot_id": snapshot_id,
            "capture_scope": observation.capture_scope,
            "window": event_window,
            "screen": observation.screen,
            "artifact_ids": artifacts.iter().map(|artifact| artifact.id.clone()).collect::<Vec<_>>(),
            "artifacts": artifacts.clone(),
            "capture": capture.as_ref().map(|capture| json!({
                "backend": capture.backend,
                "fallback_reason": capture.fallback_reason,
                "width": capture.width,
                "height": capture.height,
            })),
            "tree_consistency": {
                "structure_stable": observation.structure_stable,
                "capture_attempts": observation.capture_attempts,
            },
        }))
        .map_err(event_error)?;
    to_value(observation)
}

fn verify_condition(
    state: &DaemonState,
    request: VerifyRequest,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    let session_id = request.session_id.clone();
    with_optional_sdk_lease(state, &session_id, lease, || {
        let started = Instant::now();
        let observed = observe(
            state,
            ObserveRequest {
                session_id: request.session_id,
                window_id: request.window.id,
                include_screenshot: false,
                include_tree: true,
                include_actions: false,
            },
            false,
        )?;
        let observation: Observation = from_value(observed)?;
        let matched = condition_matches(&observation, &request.condition)?;
        to_value(VerificationResult {
            ok: true,
            matched,
            attempts: 1,
            last_snapshot_id: Some(observation.snapshot_id),
            duration_ms: duration_ms(started),
            error: None,
        })
    })
}

fn condition_matches(observation: &Observation, condition: &Value) -> Result<bool, ErrorInfo> {
    let object = condition
        .as_object()
        .filter(|value| value.len() == 1)
        .ok_or_else(|| invalid_argument("condition must contain exactly one top-level key"))?;
    let (kind, expected) = object.iter().next().expect("length checked");
    match kind.as_str() {
        "text_visible" => {
            let expected = condition_text(expected, kind)?;
            Ok(observation.elements.iter().any(|element| {
                element.states.iter().any(|state| state == "visible")
                    && (contains_case_insensitive(element.name.as_deref(), expected)
                        || element
                            .value
                            .as_str()
                            .is_some_and(|value| contains_case_insensitive(Some(value), expected)))
            }))
        }
        "tree_contains" => {
            let expected = condition_text(expected, kind)?;
            Ok(contains_case_insensitive(
                observation.tree.as_deref(),
                expected,
            ))
        }
        "window_title_contains" => {
            let expected = condition_text(expected, kind)?;
            Ok(contains_case_insensitive(
                observation.window.title.as_deref(),
                expected,
            ))
        }
        "element_exists" | "element_enabled" | "element_focused" => {
            let selector = expected
                .as_object()
                .ok_or_else(|| invalid_argument("element condition must be an object"))?;
            if selector.get("role").is_none() && selector.get("name").is_none() {
                return Err(invalid_argument("element condition requires role or name"));
            }
            Ok(observation.elements.iter().any(|element| {
                element_matches_selector(element, selector)
                    && match kind.as_str() {
                        "element_enabled" => element.states.iter().any(|state| state == "enabled"),
                        "element_focused" => element.states.iter().any(|state| state == "focused"),
                        _ => true,
                    }
            }))
        }
        _ => Err(invalid_argument("unsupported verification condition")),
    }
}

fn condition_text<'a>(value: &'a Value, kind: &str) -> Result<&'a str, ErrorInfo> {
    value
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid_argument(&format!("{kind} must be a non-empty string")))
}

fn contains_case_insensitive(value: Option<&str>, expected: &str) -> bool {
    value.is_some_and(|value| value.to_lowercase().contains(&expected.to_lowercase()))
}

fn element_matches_selector(
    element: &adh_protocol::ElementSummary,
    selector: &serde_json::Map<String, Value>,
) -> bool {
    let role_matches = selector.get("role").is_none_or(|expected| {
        expected
            .as_str()
            .is_some_and(|expected| element.role.eq_ignore_ascii_case(expected))
    });
    let name_matches = selector.get("name").is_none_or(|expected| {
        expected.as_str().is_some_and(|expected| {
            element
                .name
                .as_deref()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
        })
    });
    role_matches && name_matches
}

fn action(
    state: &DaemonState,
    method: &str,
    request: ActionRequest,
    action_value: DriverAction,
    lease: bool,
) -> Result<Value, ErrorInfo> {
    validate_action(method, &request)?;
    let window_id = windows_window_id(request.window.id.clone())?;
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        let started = Instant::now();
        let input = action_input(&request, &action_value);
        let action_event_id = append_action_event(
            state,
            "action.start",
            &request.session_id,
            method,
            None,
            json!({"method": method, "input": input}),
        )?;
        let result: Result<(DriverActionResponse, Option<DriverElementTarget>), ErrorInfo> =
            (|| {
                let pin = request
                    .element
                    .as_ref()
                    .map(|element| {
                        state
                            .snapshots
                            .pin_element(&request.session_id, &window_id, element)
                    })
                    .transpose()?;
                let resolved_target = pin.as_ref().map(|pin| pin.target.clone());
                let point_pin = request
                    .point_guard
                    .as_ref()
                    .map(|guard| {
                        state.snapshots.pin_point(
                            &request.session_id,
                            &window_id,
                            &guard.snapshot_id,
                            guard.max_age_ms,
                        )
                    })
                    .transpose()?;
                let resolved_action =
                    resolve_driver_action(&action_value, resolved_target.as_ref())?;
                let params = to_value(DriverActionRequest {
                    window_id: window_id.clone(),
                    action: resolved_action,
                    element: resolved_target.clone(),
                    at: request.at,
                    point_guard: point_pin.as_ref().map(|pin| pin.guard.clone()),
                    delivery: request.delivery.clone(),
                    verify: request.verify.clone(),
                })?;
                let value = state.driver_request(&format!("computer.{method}"), params)?;
                let response: DriverActionResponse = from_value(value)?;
                Ok((response, resolved_target))
            })();
        match result {
            Ok((response, resolved_target)) => {
                append_action_event(
                    state,
                    "action.end",
                    &request.session_id,
                    method,
                    Some(&action_event_id),
                    json!({
                        "method": method,
                        "input": input,
                        "resolved_target": resolved_target,
                        "stale_check": {
                            "status": if response.relocated { "relocated" } else { "fresh" },
                            "relocated": response.relocated,
                        },
                        "dispatch": {
                            "attempted_paths": response.attempted_paths,
                            "rejected_paths": response.rejected_paths,
                            "action_path": response.action_path,
                            "fallback_used": response.fallback_used,
                        },
                        "foreground": response.foreground,
                        "outcome": {"ok": true, "verified": response.verified},
                        "duration_ms": duration_ms(started),
                    }),
                )?;
                to_value(ActionResult { ok: true })
            }
            Err(error) => {
                if error.code == "policy_denied" {
                    let context = state
                        .sessions
                        .active_cell_event_context(&request.session_id)?;
                    state
                        .event_log
                        .append(&json!({
                            "adh_version": state.identity.adh_version,
                            "runtime_id": state.identity.runtime_id,
                            "event": "policy.denied",
                            "kind": "policy.denied",
                            "execution_id": context.as_ref().map(|value| &value.cell_id),
                            "session_id": request.session_id,
                            "cell_id": context.as_ref().map(|value| &value.cell_id),
                            "parent_event_id": action_event_id,
                            "actor": "system",
                            "entry_adapter": context.as_ref().and_then(|value| value.entry_adapter),
                            "method": method,
                            "code": error.code,
                            "message": error.message,
                            "recovery": error.recovery,
                        }))
                        .map_err(event_error)?;
                }
                append_action_event(
                    state,
                    "action.error",
                    &request.session_id,
                    method,
                    Some(&action_event_id),
                    json!({
                        "method": method,
                        "input": input,
                        "error": {
                            "code": error.code,
                            "message": error.message,
                            "recovery": error.recovery,
                            "retryable": error.retryable,
                            "details": error.details,
                        },
                        "outcome": {"ok": false},
                        "duration_ms": duration_ms(started),
                    }),
                )?;
                Err(error)
            }
        }
    })
}

fn validate_action(method: &str, request: &ActionRequest) -> Result<(), ErrorInfo> {
    if !matches!(request.delivery.as_str(), "auto" | "foreground") {
        return Err(ErrorInfo {
            code: if request.delivery == "background" {
                "background_unavailable".into()
            } else {
                "invalid_argument".into()
            },
            message: format!("delivery={:?} is unavailable.", request.delivery),
            recovery: None,
            retryable: false,
            details: [("delivery".into(), request.delivery.clone().into())]
                .into_iter()
                .collect(),
        });
    }
    if !matches!(request.verify.as_str(), "auto" | "none") {
        return Err(invalid_argument("verify must be auto or none"));
    }
    match method {
        "focus_window" if request.element.is_some() || request.at.is_some() => Err(
            invalid_argument("focus_window does not accept an element or point target"),
        ),
        "click" | "double_click" | "hover"
            if request.element.is_some() == request.at.is_some() => Err(
            invalid_argument("click, double_click, and hover require exactly one of element or at"),
        ),
        _ if request.point_guard.as_ref().is_some_and(|guard| {
            !matches!(method, "click" | "hover")
                || request.at.is_none()
                || request.element.is_some()
                || guard.snapshot_id.is_empty()
                || !(1..=5000).contains(&guard.max_age_ms)
        }) => Err(invalid_argument(
            "point_guard requires click or hover with a point, a snapshot id, and max_age_ms from 1 to 5000",
        )),
        "perform_secondary"
            if request.element.is_none()
                || request.action.as_deref().is_none_or(str::is_empty)
                || request.at.is_some() =>
        {
            Err(invalid_argument(
                "perform_secondary requires element and non-empty action",
            ))
        }
        "set_value"
            if request.element.is_none() || request.value.is_none() || request.at.is_some() =>
        {
            Err(invalid_argument("set_value requires an element and value"))
        }
        "press_key" if request.key.is_some() == request.keys.is_some() => Err(invalid_argument(
            "press_key requires exactly one of key or keys",
        )),
        "press_key"
            if request.key.as_deref().is_some_and(str::is_empty)
                || request.keys.as_ref().is_some_and(Vec::is_empty) =>
        {
            Err(invalid_argument("press_key tokens cannot be empty"))
        }
        "scroll" if request.dx == 0.0 && request.dy == 0.0 => {
            Err(invalid_argument("scroll requires non-zero dx or dy"))
        }
        "scroll" if request.element.is_some() && request.at.is_some() => Err(invalid_argument(
            "scroll element and at targets are mutually exclusive",
        )),
        "drag" if request.start.is_none() || request.end.is_none() => {
            Err(invalid_argument("drag requires start and end points"))
        }
        "drag" if request.start == request.end => {
            Err(invalid_argument("drag start and end must differ"))
        }
        _ => Ok(()),
    }
}

fn resolve_driver_action(
    action: &DriverAction,
    target: Option<&DriverElementTarget>,
) -> Result<DriverAction, ErrorInfo> {
    let DriverAction::PerformSecondary { action: requested } = action else {
        return Ok(action.clone());
    };
    let target = target.ok_or_else(|| invalid_argument("perform_secondary requires element"))?;
    let disclosed = target.actions.iter().find(|action| {
        action.id.eq_ignore_ascii_case(requested) || action.label.eq_ignore_ascii_case(requested)
    });
    disclosed
        .map(|action| DriverAction::PerformSecondary {
            action: action.id.clone(),
        })
        .ok_or_else(|| ErrorInfo {
            code: "unsupported_action".into(),
            message: format!("Secondary action {requested:?} was not disclosed by the snapshot."),
            recovery: Some("observe_include_actions".into()),
            retryable: false,
            details: [
                ("requested_action".into(), requested.clone().into()),
                (
                    "available_actions".into(),
                    serde_json::to_value(&target.actions).unwrap_or(Value::Null),
                ),
            ]
            .into_iter()
            .collect(),
        })
}

fn action_input(request: &ActionRequest, action: &DriverAction) -> Value {
    let target = request.element.as_ref().map(|element| {
        json!({
            "snapshot_id": element.snapshot_id,
            "element_index": element.element_index,
        })
    });
    let mut input = match action {
        DriverAction::FocusWindow => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "window_id": request.window.id,
        }),
        DriverAction::Click => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "at": request.at,
            "point_guard": request.point_guard.as_ref().map(|guard| json!({
                "snapshot_id": guard.snapshot_id,
                "max_age_ms": guard.max_age_ms,
            })),
        }),
        DriverAction::DoubleClick => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "at": request.at,
        }),
        DriverAction::Hover => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "at": request.at,
            "point_guard": request.point_guard.as_ref().map(|guard| json!({
                "snapshot_id": guard.snapshot_id,
                "max_age_ms": guard.max_age_ms,
            })),
        }),
        DriverAction::PerformSecondary { action } => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "action": action,
        }),
        DriverAction::TypeText { text } => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "text_length": text.chars().count(),
            "text_redacted": true,
        }),
        DriverAction::SetValue { value } => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "value_length": value.chars().count(),
            "value_redacted": true,
        }),
        DriverAction::PressKey { key, keys } => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "key": key,
            "keys": keys,
        }),
        DriverAction::Scroll { dx, dy } => json!({
            "delivery": request.delivery,
            "target": target,
            "at": request.at,
            "dx": dx,
            "dy": dy,
        }),
        DriverAction::Drag { start, end } => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "start": start,
            "end": end,
        }),
    };
    if let Some(object) = input.as_object_mut() {
        object
            .entry("window_id")
            .or_insert_with(|| json!(request.window.id.clone()));
    }
    input
}

fn append_action_event(
    state: &DaemonState,
    event: &str,
    session_id: &str,
    method: &str,
    parent_event_id: Option<&str>,
    payload: Value,
) -> Result<String, ErrorInfo> {
    let context = state.sessions.active_cell_event_context(session_id)?;
    if event == "action.start" {
        let transition = state
            .control_indicator
            .activate(session_id)
            .map_err(control_indicator_error)?;
        if transition == IndicatorTransition::Shown {
            append_control_indicator_event(state, "control_indicator.shown", session_id, None);
        }
    }
    let parent_event_id = parent_event_id.map(ToOwned::to_owned).or_else(|| {
        context
            .as_ref()
            .and_then(|value| value.start_event_id.clone())
    });
    state
        .event_log
        .append_with_id(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": event,
            "kind": event,
            "execution_id": context.as_ref().map(|value| &value.cell_id),
            "session_id": session_id,
            "cell_id": context.as_ref().map(|value| &value.cell_id),
            "parent_event_id": parent_event_id,
            "actor": "agent_python",
            "entry_adapter": context
                .as_ref()
                .and_then(|value| value.entry_adapter)
                .map_or(Value::Null, |value| json!(value)),
            "tool": method,
            "payload": payload,
        }))
        .map_err(event_error)
}

fn duration_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn close_session(state: &DaemonState, request: &CloseSessionRequest) -> Result<Value, ErrorInfo> {
    let result = state.sessions.close(&request.session_id)?;
    let transition = state
        .control_indicator
        .end(&request.session_id)
        .map_err(control_indicator_error)?;
    if transition == IndicatorTransition::Hidden {
        append_control_indicator_event(
            state,
            "control_indicator.hidden",
            &request.session_id,
            Some("session_closed"),
        );
    }
    state
        .python_workers
        .terminate(&request.session_id)
        .map_err(worker_supervisor_error)?;
    let evictions = state.snapshots.clear_session(&request.session_id)?;
    append_evictions(state, &evictions)?;
    to_value(result)
}

fn reset_python_session(
    state: &DaemonState,
    request: &CloseSessionRequest,
) -> Result<Value, ErrorInfo> {
    state
        .control_indicator
        .touch(&request.session_id)
        .map_err(control_indicator_error)?;
    state
        .python_workers
        .terminate(&request.session_id)
        .map_err(worker_supervisor_error)?;
    let reset = state.sessions.reset(&request.session_id)?;
    let info = state.sessions.attach(&request.session_id)?;
    ensure_worker(state, &info)?;
    to_value(reset)
}

fn with_optional_sdk_lease<T>(
    state: &DaemonState,
    session_id: &str,
    acquire: bool,
    operation: impl FnOnce() -> Result<T, ErrorInfo>,
) -> Result<T, ErrorInfo> {
    state
        .control_indicator
        .touch(session_id)
        .map_err(control_indicator_error)?;
    if !acquire {
        return operation();
    }
    let lease = state.sessions.acquire(session_id, LeaseOwner::Sdk)?;
    let result = operation();
    let release = state.sessions.release(session_id, &lease.lease_id);
    match (result, release) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(value), Ok(())) => Ok(value),
    }
}

fn append_control_indicator_event(
    state: &DaemonState,
    event: &str,
    session_id: &str,
    reason: Option<&str>,
) {
    let _ = state.event_log.append(&json!({
        "adh_version": state.identity.adh_version,
        "runtime_id": state.identity.runtime_id,
        "event": event,
        "kind": event,
        "session_id": session_id,
        "actor": "system",
        "entry_adapter": "internal",
        "reason": reason,
    }));
}

fn control_indicator_error(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "control_indicator_unavailable".into(),
        message: format!("trusted desktop control indicator is unavailable: {error}"),
        recovery: Some("restart_adh".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn windows_window_id(id: WindowId) -> Result<String, ErrorInfo> {
    match id {
        WindowId::String(id) => Ok(id),
        WindowId::Integer(_) => Err(ErrorInfo {
            code: "window_not_found".into(),
            message: "Windows window ids are opaque strings.".into(),
            recovery: Some("list_windows".into()),
            retryable: true,
            details: Default::default(),
        }),
    }
}

fn default_verify() -> String {
    "auto".into()
}

fn invalid_argument(message: &str) -> ErrorInfo {
    ErrorInfo {
        code: "invalid_argument".into(),
        message: message.into(),
        recovery: None,
        retryable: false,
        details: Default::default(),
    }
}

fn cleanup_artifacts(state: &DaemonState) -> Result<(), ErrorInfo> {
    for artifact in state.artifacts.cleanup().map_err(artifact_error)? {
        append_artifact_event(state, "artifact.deleted", &artifact)?;
    }
    Ok(())
}

fn append_artifact_event(
    state: &DaemonState,
    event: &str,
    artifact: &adh_protocol::ArtifactRef,
) -> Result<(), ErrorInfo> {
    state
        .event_log
        .append(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": event,
            "artifact": {
                "id": artifact.id,
                "kind": artifact.kind,
                "media_type": artifact.media_type,
                "size_bytes": artifact.size_bytes,
                "redacted": artifact.redacted,
                "truncated": artifact.truncated,
            },
        }))
        .map_err(event_error)
}

fn append_evictions(state: &DaemonState, evictions: &[SnapshotEviction]) -> Result<(), ErrorInfo> {
    for eviction in evictions {
        state
            .event_log
            .append(&json!({
                "adh_version": state.identity.adh_version,
                "runtime_id": state.identity.runtime_id,
                "event": "snapshot.evicted",
                "session_id": eviction.session_id,
                "snapshot_id": eviction.snapshot_id,
                "reason": eviction.reason,
            }))
            .map_err(event_error)?;
    }
    Ok(())
}

impl DaemonState {
    fn driver_status(&self) -> Result<DriverStatus, ErrorInfo> {
        let mut driver = self.driver.lock().map_err(lock_error)?;
        if self.control_indicator.stop_requested() || self.shutdown.load(Ordering::Acquire) {
            return Err(user_stopped_error());
        }
        driver
            .ensure_running(Duration::from_secs(5))
            .map_err(driver_error)
    }

    fn driver_request(&self, method: &str, params: Value) -> Result<Value, ErrorInfo> {
        let mut driver = self.driver.lock().map_err(lock_error)?;
        if self.control_indicator.stop_requested() || self.shutdown.load(Ordering::Acquire) {
            return Err(user_stopped_error());
        }
        let started = Instant::now();
        let original_pid = driver.pid();
        let mut retried = false;
        loop {
            let remaining = DRIVER_TIMEOUT.saturating_sub(started.elapsed());
            let result = driver.request(method, params.clone(), remaining);
            let mut error = match result {
                Ok(value) => {
                    if retried || driver.pid() != original_pid {
                        let _ = self.event_log.health(
                            self.session.terminal_session_id,
                            &json!({
                                "event": "driver.recovered",
                                "adh_version": self.identity.adh_version,
                                "previous_pid": original_pid,
                                "driver_pid": driver.pid(),
                                "method": method,
                                "retry_count": u8::from(retried),
                                "elapsed_ms": duration_ms(started),
                            }),
                        );
                    }
                    return Ok(value);
                }
                Err(error) if error.details.contains_key("driver_request_id") => error,
                Err(error) => return Err(error),
            };
            let retry = !retried
                && read_only(method)
                && error.retryable
                && started.elapsed() + Duration::from_millis(30) < DRIVER_TIMEOUT;
            error
                .details
                .insert("retry_count".into(), json!(u8::from(retried)));
            let _ = self.event_log.health(
                self.session.terminal_session_id,
                &json!({
                    "event": "driver.transport_error",
                    "adh_version": self.identity.adh_version,
                    "method": method,
                    "error_code": error.code,
                    "request_id": error.details.get("driver_request_id"),
                    "driver_pid": error.details.get("driver_pid"),
                    "phase": error.details.get("phase"),
                    "os_error": error.details.get("os_error"),
                    "io_kind": error.details.get("io_kind"),
                    "action_outcome_unknown": error.details.get("action_outcome_unknown"),
                    "retry_count": u8::from(retried),
                    "elapsed_ms": duration_ms(started),
                    "will_retry": retry,
                }),
            );
            if !retry {
                return Err(error);
            }
            // Allow a disconnecting pipe instance to close before reconnecting.
            std::thread::sleep(Duration::from_millis(30));
            if self.control_indicator.stop_requested() || self.shutdown.load(Ordering::Acquire) {
                return Err(user_stopped_error());
            }
            if started.elapsed() >= DRIVER_TIMEOUT {
                return Err(error);
            }
            retried = true;
        }
    }

    pub(crate) fn shutdown_driver(&self) -> Result<(), ErrorInfo> {
        self.driver
            .lock()
            .map_err(lock_error)?
            .shutdown()
            .map_err(driver_error)
    }
}

fn user_stopped_error() -> ErrorInfo {
    ErrorInfo {
        code: "desktop_control_stopped".into(),
        message: "Desktop control has been stopped; do not automatically restart the task.".into(),
        recovery: Some("resume_only_on_user_request".into()),
        retryable: false,
        details: Default::default(),
    }
}

fn outcome(
    state: &DaemonState,
    request_id: &str,
    result: Result<Value, ErrorInfo>,
    shutdown: bool,
) -> RouteOutcome {
    let (ok, result, error) = match result {
        Ok(value) => (true, Some(value), None),
        Err(error) => (false, None, Some(error)),
    };
    RouteOutcome {
        response: ResponseEnvelope {
            id: request_id.to_owned(),
            adh_version: state.identity.adh_version.clone(),
            runtime_id: state.identity.runtime_id.clone(),
            ok,
            result,
            error,
        },
        shutdown,
    }
}

fn decode<T: DeserializeOwned>(value: &Value) -> Result<T, ErrorInfo> {
    serde_json::from_value(value.clone()).map_err(|error| ErrorInfo {
        code: "invalid_argument".into(),
        message: error.to_string(),
        recovery: None,
        retryable: false,
        details: Default::default(),
    })
}

fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, ErrorInfo> {
    serde_json::from_value(value).map_err(protocol_error)
}

fn to_value(value: impl serde::Serialize) -> Result<Value, ErrorInfo> {
    serde_json::to_value(value).map_err(protocol_error)
}

fn protocol_error(error: serde_json::Error) -> ErrorInfo {
    ErrorInfo {
        code: "serialization_failed".into(),
        message: error.to_string(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn protocol_contract_error(message: &str) -> ErrorInfo {
    ErrorInfo {
        code: "serialization_failed".into(),
        message: message.into(),
        recovery: Some("restart_driver".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn driver_error(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "driver_unavailable".into(),
        message: error.to_string(),
        recovery: Some("restart_driver".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn artifact_error(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "observation_failed".into(),
        message: error.to_string(),
        recovery: Some("check_data_root".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn event_error(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: error.to_string(),
        recovery: Some("check_data_root".into()),
        retryable: true,
        details: Default::default(),
    }
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: "A daemon lock is poisoned.".into(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use adh_protocol::{ElementSummary, SecondaryAction};

    #[test]
    fn maintenance_requires_exclusive_admission_and_no_open_sessions() {
        let gate = RwLock::new(());
        let sessions = SessionRegistry::new();
        let shutdown = AtomicBool::new(false);
        let refused = || {
            let err =
                stop_if_idle(&gate, &sessions, &shutdown, || panic!("must not stop")).unwrap_err();
            assert_eq!(err.code, "session_busy");
            assert!(!shutdown.load(Ordering::Acquire));
        };
        let pending = gate.read().unwrap();
        refused();
        drop(pending);
        let id = sessions.create().unwrap().session_id;
        assert_eq!(sessions.counts().unwrap(), (1, 0));
        refused();
        let lease = sessions.acquire(&id, LeaseOwner::Sdk).unwrap();
        assert_eq!(sessions.counts().unwrap(), (1, 1));
        refused();
        sessions.release(&id, &lease.lease_id).unwrap();
        sessions.close(&id).unwrap();
        assert!(stop_if_idle(&gate, &sessions, &shutdown, || Err(maintenance_busy())).is_err());
        assert!(!shutdown.load(Ordering::Acquire));
        stop_if_idle(&gate, &sessions, &shutdown, || {
            assert!(gate.try_read().is_err());
            Ok(())
        })
        .unwrap();
        assert!(shutdown.load(Ordering::Acquire));
    }

    fn observed() -> Observation {
        Observation {
            session_id: "session".into(),
            snapshot_id: "snapshot".into(),
            platform: Platform::Windows,
            window: WindowRef {
                app: "notepad.exe".into(),
                id: WindowId::String("hwnd:1".into()),
                title: Some("Notes - Notepad".into()),
                pid: Some(123),
                bounds: None,
                dpi: None,
                visible: None,
                minimized: None,
                maximized: None,
            },
            screen: None,
            tree: Some("[0] window Notes\n  [1] textbox Editor hello world\n".into()),
            elements: vec![ElementSummary {
                element_index: 1,
                parent_index: None,
                depth: 0,
                role: "textbox".into(),
                name: Some("Editor".into()),
                value: json!("hello world"),
                automation_id: None,
                class_name: None,
                bounds: None,
                states: vec!["enabled".into(), "visible".into(), "focused".into()],
                actions: vec![],
            }],
            element_count: 1,
            raw_node_count: 2,
            text_truncated: false,
            structure_stable: Some(true),
            capture_attempts: 2,
            capture_scope: CaptureScope::Window,
            capture_failures: vec![],
            artifacts: vec![],
        }
    }

    #[test]
    fn verification_conditions_match_one_observation() {
        let observation = observed();
        for condition in [
            json!({"text_visible": "HELLO"}),
            json!({"tree_contains": "textbox editor"}),
            json!({"window_title_contains": "notepad"}),
            json!({"element_exists": {"role": "textbox", "name": "editor"}}),
            json!({"element_enabled": {"name": "Editor"}}),
            json!({"element_focused": {"role": "TEXTBOX"}}),
        ] {
            assert!(condition_matches(&observation, &condition).expect("valid condition"));
        }
        assert!(
            !condition_matches(&observation, &json!({"text_visible": "missing"}))
                .expect("valid mismatch")
        );
        assert_eq!(
            condition_matches(&observation, &json!({"unsupported": true}))
                .expect_err("unknown condition")
                .code,
            "invalid_argument"
        );
    }

    #[test]
    fn secondary_action_must_be_disclosed_and_resolves_label() {
        let target = DriverElementTarget {
            snapshot_id: "snapshot".into(),
            element_index: 1,
            role: "checkbox".into(),
            name: Some("Remember me".into()),
            automation_id: None,
            class_name: None,
            bounds: None,
            actions: vec![SecondaryAction {
                id: "toggle".into(),
                label: "Toggle".into(),
            }],
        };
        assert_eq!(
            resolve_driver_action(
                &DriverAction::PerformSecondary {
                    action: "TOGGLE".into(),
                },
                Some(&target),
            )
            .expect("disclosed label"),
            DriverAction::PerformSecondary {
                action: "toggle".into(),
            }
        );
        assert_eq!(
            resolve_driver_action(
                &DriverAction::PerformSecondary {
                    action: "invoke".into(),
                },
                Some(&target),
            )
            .expect_err("undisclosed action")
            .code,
            "unsupported_action"
        );
    }
}
