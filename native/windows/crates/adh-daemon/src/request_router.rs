use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use adh_protocol::{
    AttachSessionRequest, CloseSessionRequest, ErrorInfo, ReleaseSessionLeaseRequest,
    RequestEnvelope, ResponseEnvelope, SessionLeaseRequest, VersionIdentity,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::doctor_command::build_doctor_report;
use crate::driver_supervisor::{DriverStatus, DriverSupervisor};
use crate::event_log_writer::EventLogWriter;
use crate::{DataRoot, InstallLayout, RuntimeManifest, SessionRegistry};

pub struct DaemonState {
    pub identity: VersionIdentity,
    pub layout: InstallLayout,
    pub data_root: DataRoot,
    pub manifest: RuntimeManifest,
    pub session: adh_windows_bindings::SessionIdentity,
    pub pipe_name: String,
    pub driver: Mutex<DriverSupervisor>,
    pub sessions: SessionRegistry,
    pub event_log: EventLogWriter,
    pub shutdown: AtomicBool,
}

pub struct RouteOutcome {
    pub response: ResponseEnvelope,
    pub shutdown: bool,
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
        "session.attach" => decode::<AttachSessionRequest>(&request.params).and_then(|params| {
            state
                .sessions
                .attach(&params.session_id)
                .and_then(|value| serde_json::to_value(value).map_err(protocol_error))
        }),
        "session.close" => decode::<CloseSessionRequest>(&request.params).and_then(|params| {
            state
                .sessions
                .close(&params.session_id)
                .and_then(|value| serde_json::to_value(value).map_err(protocol_error))
        }),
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
        "daemon.shutdown" => state.shutdown_driver().map(|()| json!({"stopping": true})),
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

impl DaemonState {
    fn driver_status(&self) -> Result<DriverStatus, ErrorInfo> {
        self.driver
            .lock()
            .map_err(lock_error)?
            .ensure_running(Duration::from_secs(5))
            .map_err(driver_error)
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

fn protocol_error(error: serde_json::Error) -> ErrorInfo {
    ErrorInfo {
        code: "serialization_failed".into(),
        message: error.to_string(),
        recovery: Some("restart_daemon".into()),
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

fn lock_error<T>(_: std::sync::PoisonError<T>) -> ErrorInfo {
    ErrorInfo {
        code: "daemon_unavailable".into(),
        message: "A daemon lock is poisoned.".into(),
        recovery: Some("restart_daemon".into()),
        retryable: true,
        details: Default::default(),
    }
}
