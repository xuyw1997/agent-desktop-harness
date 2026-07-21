use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use adh_protocol::{
    ActionResult, ArtifactType, AttachSessionRequest, CellRequest, CellResult, CellStatus,
    CloseSessionRequest, CoordinateSpace, DriverAction, DriverActionRequest, DriverActionResponse,
    DriverElementTarget, DriverGetWindowRequest, DriverLaunchRequest, DriverLaunchResponse,
    DriverListWindowsRequest, DriverObservation, DriverObserveRequest, DriverWindow, ElementRef,
    ErrorInfo, LaunchResult, LeaseOwner, Observation, Platform, Point, ReleaseSessionLeaseRequest,
    RequestEnvelope, ResponseEnvelope, ScreenInfo, SessionLeaseRequest, StartSessionRequest,
    VersionIdentity, WindowId, WindowRef, WorkerCapabilityContext, WorkerCellRequest,
    WorkerChildRequest, WorkerChildResult,
};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::artifact_store::ArtifactStore;
use crate::doctor_command::build_doctor_report;
use crate::driver_supervisor::{DriverStatus, DriverSupervisor};
use crate::event_log_writer::EventLogWriter;
use crate::python_worker_supervisor::PythonWorkerSupervisor;
use crate::snapshot_store::{SnapshotEviction, SnapshotStore};
use crate::{DataRoot, InstallLayout, RuntimeManifest, SessionRegistry};

const DRIVER_TIMEOUT: Duration = Duration::from_secs(15);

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
    pub shutdown: AtomicBool,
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
struct ActionRequest {
    session_id: String,
    window: WindowRef,
    element: Option<ElementRef>,
    at: Option<Point>,
    delivery: String,
    #[serde(default = "default_verify")]
    verify: String,
    text: Option<String>,
    key: Option<String>,
    keys: Option<Vec<String>>,
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
}

pub fn route(state: &DaemonState, request: RequestEnvelope) -> RouteOutcome {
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
    let result = match method.as_str() {
        "daemon.status" => Ok(json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "pid": std::process::id(),
            "pipe_name": state.pipe_name,
            "user_sid": state.session.user_sid,
            "terminal_session_id": state.session.terminal_session_id,
        })),
        "doctor" | "windows.status" => {
            let driver = state.driver_status().map_err(|error| error.message);
            serde_json::to_value(build_doctor_report(
                &state.layout,
                &state.data_root,
                &state.manifest,
                &state.session,
                &state.pipe_name,
                driver,
            ))
            .map_err(protocol_error)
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
        "computer.list_windows" => decode::<ListWindowsRequest>(&request.params)
            .and_then(|params| list_windows(state, params, true)),
        "computer.get_window" => decode::<GetWindowRequest>(&request.params)
            .and_then(|params| get_window(state, params, true)),
        "computer.launch_app" => decode::<LaunchAppRequest>(&request.params)
            .and_then(|params| launch_app(state, params, true)),
        "computer.observe" => decode::<ObserveRequest>(&request.params)
            .and_then(|params| observe(state, params, true)),
        "computer.click" => decode::<ActionRequest>(&request.params)
            .and_then(|params| action(state, "click", params, DriverAction::Click, true)),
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
    let shutdown = method == "daemon.shutdown" && result.is_ok();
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
    if state
        .python_workers
        .generation(&info.session_id)
        .map_err(worker_supervisor_error)?
        .is_some()
    {
        return Ok(());
    }
    let generation = info.worker_generation.unwrap_or(1);
    let pid = state
        .python_workers
        .spawn(
            &info.session_id,
            generation,
            &state.session.user_sid,
            &state.pipe_name,
        )
        .map_err(worker_supervisor_error)?;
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
    state
        .event_log
        .append(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": "python.cell.start",
            "session_id": info.session_id,
            "worker_generation": lease.worker_generation,
            "cell_id": lease.cell_id,
            "entry_adapter": request.entry_adapter,
            "source_redacted": true,
            "source_length": request.code.len(),
        }))
        .map_err(event_error)?;

    match state.python_workers.execute(
        &info.session_id,
        &worker_request,
        Duration::from_millis(request.timeout_ms),
    ) {
        Ok(mut result) => {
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
                    "session_id": info.session_id,
                    "worker_generation": result.worker_generation,
                    "cell_id": result.cell_id,
                    "status": result.status,
                    "completed_action_count": result.completed_action_count,
                    "has_side_effects": result.has_side_effects,
                    "partial_effects": result.partial_effects,
                    "source_redacted": true,
                }))
                .map_err(event_error)?;
            to_value(result)
        }
        Err(error) => {
            let timed_out = error.kind() == std::io::ErrorKind::TimedOut;
            let progress = state.sessions.cell_progress(&lease).unwrap_or_default();
            let worker_pid = state.sessions.worker_pid(&info.session_id)?;
            let _ = state.python_workers.terminate(&info.session_id);
            if let Some(pid) = worker_pid {
                let _ = state.sessions.worker_exited(&info.session_id, pid);
            }
            let refreshed = state.sessions.attach(&info.session_id)?;
            let _ = ensure_worker(state, &refreshed);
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
                stdout: String::new(),
                stderr: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                child_event_ids: progress.child_event_ids,
                artifacts: Vec::new(),
                duration_ms: duration_ms(started),
                error: Some(ErrorInfo {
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
                }),
            };
            state
                .event_log
                .append(&json!({
                    "adh_version": state.identity.adh_version,
                    "runtime_id": state.identity.runtime_id,
                    "event": if timed_out { "python.cell.timeout" } else { "python.cell.error" },
                    "session_id": info.session_id,
                    "worker_generation": result.worker_generation,
                    "cell_id": lease.cell_id,
                    "status": result.status,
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
            | "computer.click"
            | "computer.type_text"
            | "computer.press_key"
            | "computer.scroll"
    );
    let result = dispatch_worker_child(state, &request);
    let event_id = state
        .event_log
        .append_with_id(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": if result.is_ok() { "python.child.end" } else { "python.child.error" },
            "session_id": request.session_id,
            "worker_generation": request.worker_generation,
            "cell_id": request.cell_id,
            "method": request.method,
            "is_action": is_action,
            "ok": result.is_ok(),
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
        "computer.get_window" => {
            decode::<GetWindowRequest>(&params).and_then(|value| get_window(state, value, false))
        }
        "computer.launch_app" => {
            decode::<LaunchAppRequest>(&params).and_then(|value| launch_app(state, value, false))
        }
        "computer.observe" => {
            decode::<ObserveRequest>(&params).and_then(|value| observe(state, value, false))
        }
        "computer.click" => decode::<ActionRequest>(&params)
            .and_then(|value| action(state, "click", value, DriverAction::Click, false)),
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
        _ => Err(invalid_argument(
            "worker child method must be a ready computer.* method",
        )),
    }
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
            "windows.process.create"
        };
        let input = json!({
            "app": request.app,
            "aumid": request.aumid,
            "args_count": request.args.len(),
            "args_redacted": !request.args.is_empty(),
            "wait_for_window_ms": request.wait_for_window_ms,
        });
        append_action_event(
            state,
            "action.start",
            &request.session_id,
            "launch_app",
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
                append_action_event(
                    state,
                    "action.end",
                    &request.session_id,
                    "launch_app",
                    json!({
                        "method": "launch_app",
                        "input": input,
                        "dispatch": {
                            "attempted_paths": [path],
                            "rejected_paths": [],
                            "action_path": path,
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
                    json!({
                        "method": "launch_app",
                        "input": input,
                        "error": {
                            "code": error.code,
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
    if request.include_actions {
        return Err(ErrorInfo {
            code: "platform_not_supported".into(),
            message: "observe(include_actions=true) is not ready on Windows.".into(),
            recovery: None,
            retryable: false,
            details: [("option".into(), "observe.include_actions".into())]
                .into_iter()
                .collect(),
        });
    }
    let window_id = windows_window_id(request.window_id)?;
    with_optional_sdk_lease(state, &request.session_id, lease, || {
        cleanup_artifacts(state)?;
        let screenshot = if request.include_screenshot {
            Some(state.artifacts.allocate("bmp").map_err(artifact_error)?)
        } else {
            None
        };
        let params = to_value(DriverObserveRequest {
            window_id: window_id.clone(),
            include_screenshot: request.include_screenshot,
            include_tree: request.include_tree,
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
    ) = if let Some(tree) = observed.tree {
        let payload = serde_json::to_vec(&json!({
            "window": observed.window.window,
            "elements": tree.full_elements,
            "raw_node_count": tree.raw_node_count,
            "text_truncated": tree.text_truncated,
            "structure_stable": tree.structure_stable,
            "capture_attempts": tree.capture_attempts,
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
        )
    };
    let element_count = u64::try_from(elements.len()).unwrap_or(u64::MAX);
    let (snapshot_id, evictions) =
        state
            .snapshots
            .insert(session_id, window_id, full_elements, artifacts.clone())?;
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
        artifacts: artifacts.clone(),
    };
    state
        .event_log
        .append(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": "observe",
            "session_id": session_id,
            "snapshot_id": snapshot_id,
            "window": event_window,
            "screen": observation.screen,
            "artifact_ids": artifacts.iter().map(|artifact| artifact.id.clone()).collect::<Vec<_>>(),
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
        append_action_event(
            state,
            "action.start",
            &request.session_id,
            method,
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
                let params = to_value(DriverActionRequest {
                    window_id: window_id.clone(),
                    action: action_value.clone(),
                    element: resolved_target.clone(),
                    at: request.at,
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
                    state
                        .event_log
                        .append(&json!({
                            "adh_version": state.identity.adh_version,
                            "runtime_id": state.identity.runtime_id,
                            "event": "policy.denied",
                            "kind": "policy.denied",
                            "session_id": request.session_id,
                            "method": method,
                            "code": error.code,
                            "recovery": error.recovery,
                        }))
                        .map_err(event_error)?;
                }
                append_action_event(
                    state,
                    "action.error",
                    &request.session_id,
                    method,
                    json!({
                        "method": method,
                        "input": input,
                        "error": {
                            "code": error.code,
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
        "click" if request.element.is_some() == request.at.is_some() => Err(invalid_argument(
            "click requires exactly one of element or at",
        )),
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
        _ => Ok(()),
    }
}

fn action_input(request: &ActionRequest, action: &DriverAction) -> Value {
    let target = request.element.as_ref().map(|element| {
        json!({
            "snapshot_id": element.snapshot_id,
            "element_index": element.element_index,
        })
    });
    match action {
        DriverAction::Click => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "at": request.at,
        }),
        DriverAction::TypeText { text } => json!({
            "delivery": request.delivery,
            "verify": request.verify,
            "target": target,
            "text_length": text.chars().count(),
            "text_redacted": true,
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
    }
}

fn append_action_event(
    state: &DaemonState,
    event: &str,
    session_id: &str,
    method: &str,
    payload: Value,
) -> Result<(), ErrorInfo> {
    state
        .event_log
        .append(&json!({
            "adh_version": state.identity.adh_version,
            "runtime_id": state.identity.runtime_id,
            "event": event,
            "kind": event,
            "session_id": session_id,
            "actor": "agent_python",
            "entry_adapter": "sdk",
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
        self.driver
            .lock()
            .map_err(lock_error)?
            .ensure_running(Duration::from_secs(5))
            .map_err(driver_error)
    }

    fn driver_request(&self, method: &str, params: Value) -> Result<Value, ErrorInfo> {
        self.driver
            .lock()
            .map_err(lock_error)?
            .request(method, params, DRIVER_TIMEOUT)
    }

    fn shutdown_driver(&self) -> Result<(), ErrorInfo> {
        self.driver
            .lock()
            .map_err(lock_error)?
            .shutdown()
            .map_err(driver_error)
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
