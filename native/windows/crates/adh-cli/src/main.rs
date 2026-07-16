use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use adh_daemon::runtime::{
    data_root, dev_install_root, validate_dev_install_root, RUNTIME_MANIFEST_NAME,
};
use adh_daemon::{ClientError, DaemonClient, DataRoot, InstallLayout, RuntimeManifest};
use adh_protocol::{
    DoctorIssue, DoctorMode, DoctorReport, InstallChannel, InstallIdentity, IssueSeverity, Platform,
};
use adh_windows_bindings::{
    current_session_identity, install_crash_handler, process_is_running, spawn_process_no_inherit,
};
use serde_json::{json, Value};

fn main() -> ExitCode {
    let crash_root = data_root()
        .map(|root| root.join("crash"))
        .unwrap_or_else(|_| std::env::temp_dir().join("ADH-crash"));
    install_crash_handler("adh", &crash_root);
    match run(std::env::args_os().skip(1).collect()) {
        Ok(value) => {
            print_json(&value);
            ExitCode::SUCCESS
        }
        Err(error) => {
            print_json(&json!({
                "ok": false,
                "error": error.code,
                "message": error.message
            }));
            ExitCode::from(error.exit_code)
        }
    }
}

struct CliFailure {
    code: String,
    message: String,
    exit_code: u8,
}

impl CliFailure {
    fn new(code: &str, error: impl std::fmt::Display) -> Self {
        Self {
            code: code.to_owned(),
            message: error.to_string(),
            exit_code: 1,
        }
    }
}

fn run(arguments: Vec<std::ffi::OsString>) -> Result<Value, CliFailure> {
    let arguments = arguments
        .into_iter()
        .filter(|argument| argument != OsStr::new("--json"))
        .collect::<Vec<_>>();
    if arguments.as_slice() == [OsStr::new("--version")] {
        return Ok(json!({"adh_version": env!("CARGO_PKG_VERSION")}));
    }
    if arguments.first() != Some(&OsStr::new("dev").to_os_string()) {
        return Err(CliFailure::new(
            "invalid_argument",
            "Stage 2 supports native `adh dev` bootstrap commands.",
        ));
    }
    let command = arguments
        .get(1)
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    match command {
        "build-windows" => build_status(),
        "install-windows" => {
            if !arguments.iter().any(|value| value == OsStr::new("--user")) {
                return Err(CliFailure::new(
                    "invalid_argument",
                    "install-windows requires --user",
                ));
            }
            install_windows()
        }
        "start-daemon" => start_daemon(),
        "stop-daemon" => stop_daemon(),
        "doctor" => doctor(),
        "status" => daemon_request("daemon.status", json!({})),
        "windows" => handle_windows(&arguments[2..]),
        _ => Err(CliFailure::new(
            "invalid_argument",
            "unknown Stage 2 dev command",
        )),
    }
}

fn handle_windows(arguments: &[std::ffi::OsString]) -> Result<Value, CliFailure> {
    match arguments.first().and_then(|value| value.to_str()) {
        Some("driver-status") => daemon_request("driver.status", json!({})),
        Some("restart-driver") => {
            daemon_request("driver.crash_for_test", json!({}))?;
            daemon_request("driver.status", json!({}))
        }
        Some("restart-daemon") => {
            let _ = stop_daemon();
            start_daemon()
        }
        Some("repair-pipe") => {
            let session = current_session_identity()
                .map_err(|error| CliFailure::new("permission_denied", error))?;
            Ok(json!({
                "ok": true,
                "dry_run": true,
                "pipe_name": session.pipe_name(true),
                "acl": format!("D:P(A;;GA;;;{})", session.user_sid),
                "steps": ["adh dev stop-daemon", "adh dev start-daemon"],
                "requires_admin": false
            }))
        }
        _ => Err(CliFailure::new(
            "invalid_argument",
            "unknown Stage 2 Windows command",
        )),
    }
}

fn build_status() -> Result<Value, CliFailure> {
    let layout = InstallLayout::from_current_executable()
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let binaries = [
        layout.cli_path(),
        layout.daemon_path(),
        layout.driver_path(),
    ];
    Ok(json!({
        "ok": binaries.iter().all(|path| path.is_file()),
        "build_root": layout.install_root,
        "binaries": binaries.iter().map(|path| json!({
            "path": path,
            "present": path.is_file()
        })).collect::<Vec<_>>()
    }))
}

fn install_windows() -> Result<Value, CliFailure> {
    let source = InstallLayout::from_current_executable()
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let session =
        current_session_identity().map_err(|error| CliFailure::new("permission_denied", error))?;
    let destination =
        dev_install_root().map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    validate_dev_install_root(&destination)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let data = DataRoot::initialize(
        data_root().map_err(|error| CliFailure::new("install_stable_binaries", error))?,
    )
    .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    refuse_running_processes(&data, &session)?;

    let staging = destination.with_file_name(format!("ADH Dev.staging-{}", std::process::id()));
    if staging.exists() {
        fs::remove_dir_all(&staging)
            .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    }
    fs::create_dir_all(staging.join("symbols"))
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    for name in ["adh.exe", "adhd.exe", "adh-windows-driver.exe"] {
        copy_required(&source.install_root.join(name), &staging.join(name))?;
    }
    copy_required(&source.manifest_path, &staging.join(RUNTIME_MANIFEST_NAME))?;
    for pdb in ["adh.pdb", "adhd.pdb", "adh_windows_driver.pdb"] {
        let source_pdb = source.install_root.join(pdb);
        if source_pdb.is_file() {
            fs::copy(&source_pdb, staging.join("symbols").join(pdb))
                .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
        }
    }
    if destination.exists() {
        fs::remove_dir_all(&destination)
            .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    }
    fs::rename(&staging, &destination)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    start_daemon()?;
    doctor()
}

fn refuse_running_processes(
    data: &DataRoot,
    session: &adh_windows_bindings::SessionIdentity,
) -> Result<(), CliFailure> {
    let daemon_pid = data
        .sessions()
        .join(format!("daemon-{}.pid", session.terminal_session_id));
    if pid_file_is_running(&daemon_pid)? {
        return Err(CliFailure::new(
            "processes_running",
            "adhd.exe is still running; run `adh dev stop-daemon` first",
        ));
    }
    let driver_status = data
        .sessions()
        .join(format!("driver-{}.json", session.terminal_session_id));
    if driver_status.is_file() {
        let value: Value = serde_json::from_slice(
            &fs::read(&driver_status)
                .map_err(|error| CliFailure::new("processes_running", error))?,
        )
        .map_err(|error| CliFailure::new("processes_running", error))?;
        if let Some(pid) = value.get("pid").and_then(Value::as_u64) {
            if process_is_running(pid as u32)
                .map_err(|error| CliFailure::new("processes_running", error))?
            {
                return Err(CliFailure::new(
                    "processes_running",
                    "adh-windows-driver.exe is still running; stop the daemon first",
                ));
            }
        }
    }
    Ok(())
}

fn pid_file_is_running(path: &Path) -> Result<bool, CliFailure> {
    if !path.is_file() {
        return Ok(false);
    }
    let pid = fs::read_to_string(path)
        .map_err(|error| CliFailure::new("processes_running", error))?
        .trim()
        .parse::<u32>()
        .map_err(|error| CliFailure::new("processes_running", error))?;
    process_is_running(pid).map_err(|error| CliFailure::new("processes_running", error))
}

fn copy_required(source: &Path, destination: &Path) -> Result<(), CliFailure> {
    if !source.is_file() {
        return Err(CliFailure::new(
            "install_stable_binaries",
            format!("required build artifact is missing: {}", source.display()),
        ));
    }
    fs::copy(source, destination)
        .map(|_| ())
        .map_err(|error| CliFailure::new("install_stable_binaries", error))
}

fn start_daemon() -> Result<Value, CliFailure> {
    if let Ok(status) = daemon_request("daemon.status", json!({})) {
        return Ok(json!({"ok": true, "already_running": true, "status": status}));
    }
    let layout = installed_layout()?;
    DataRoot::initialize(layout.data_root.clone())
        .map_err(|error| CliFailure::new("start_daemon", error))?;
    spawn_process_no_inherit(&layout.daemon_path(), &layout.install_root)
        .map_err(|error| CliFailure::new("start_daemon", error))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(status) = daemon_request("daemon.status", json!({})) {
            return Ok(json!({"ok": true, "already_running": false, "status": status}));
        }
        if Instant::now() >= deadline {
            return Err(CliFailure::new(
                "daemon_unavailable",
                "daemon did not become reachable before timeout",
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn stop_daemon() -> Result<Value, CliFailure> {
    let status = daemon_request("daemon.status", json!({}));
    let pid = status
        .as_ref()
        .ok()
        .and_then(|value| value.get("pid"))
        .and_then(Value::as_u64)
        .map(|value| value as u32);
    match daemon_request("daemon.shutdown", json!({})) {
        Ok(result) => {
            if let Some(pid) = pid {
                let deadline = Instant::now() + Duration::from_secs(5);
                while process_is_running(pid)
                    .map_err(|error| CliFailure::new("stop_daemon", error))?
                {
                    if Instant::now() >= deadline {
                        return Err(CliFailure::new(
                            "stop_daemon",
                            "daemon did not exit before timeout",
                        ));
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
            Ok(json!({"ok": true, "result": result}))
        }
        Err(error) if error.code == "daemon_unavailable" => {
            Ok(json!({"ok": true, "already_stopped": true}))
        }
        Err(error) => Err(error),
    }
}

fn doctor() -> Result<Value, CliFailure> {
    match daemon_request("doctor", json!({})) {
        Ok(report) => Ok(report),
        Err(error) if error.code == "daemon_unavailable" => fallback_doctor(error),
        Err(error) => Err(error),
    }
}

fn fallback_doctor(error: CliFailure) -> Result<Value, CliFailure> {
    let layout = installed_layout().or_else(|_| {
        InstallLayout::from_current_executable()
            .map_err(|source| CliFailure::new("install_stable_binaries", source))
    })?;
    let manifest = RuntimeManifest::load(&layout.manifest_path)
        .map_err(|source| CliFailure::new("install_stable_binaries", source))?;
    serde_json::to_value(DoctorReport {
        adh_version: manifest.adh_version,
        platform: Platform::Windows,
        mode: DoctorMode::Dev,
        ready: false,
        issues: vec![DoctorIssue {
            code: "daemon_unavailable".into(),
            severity: IssueSeverity::Error,
            message: error.message,
            recovery: Some("start_daemon".into()),
        }],
        next_action: Some("start_daemon".into()),
        install: InstallIdentity {
            install_channel: InstallChannel::Dev,
            install_root: layout.install_root.display().to_string(),
            runtime_id: manifest.runtime_id,
        },
        platform_details: [(
            "ipc".into(),
            json!({"reachable": false, "pipe_name": current_session_identity().ok().map(|s| s.pipe_name(true))}),
        )]
        .into_iter()
        .collect(),
    })
    .map_err(|source| CliFailure::new("serialization_failed", source))
}

fn daemon_request(method: &str, params: Value) -> Result<Value, CliFailure> {
    let layout = installed_layout().or_else(|_| {
        InstallLayout::from_current_executable()
            .map_err(|error| CliFailure::new("install_stable_binaries", error))
    })?;
    let manifest = RuntimeManifest::load(&layout.manifest_path)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let session =
        current_session_identity().map_err(|error| CliFailure::new("permission_denied", error))?;
    DaemonClient::new(&session, manifest.identity())
        .request(method, params)
        .map_err(map_client_error)
}

fn installed_layout() -> Result<InstallLayout, CliFailure> {
    let install_root =
        dev_install_root().map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let manifest_path = install_root.join(RUNTIME_MANIFEST_NAME);
    if !manifest_path.is_file() {
        return Err(CliFailure::new(
            "install_stable_binaries",
            "the Stage 2 dev payload is not installed",
        ));
    }
    Ok(InstallLayout {
        install_root,
        data_root: data_root()
            .map_err(|error| CliFailure::new("install_stable_binaries", error))?,
        manifest_path,
    })
}

fn map_client_error(error: ClientError) -> CliFailure {
    match error {
        ClientError::Remote(error) => CliFailure {
            code: error.code,
            message: error.message,
            exit_code: 1,
        },
        ClientError::Io(error) => CliFailure::new("daemon_unavailable", error),
        ClientError::Protocol(message) => CliFailure::new("protocol_error", message),
    }
}

fn print_json(value: &Value) {
    match serde_json::to_string_pretty(value) {
        Ok(payload) => println!("{payload}"),
        Err(error) => eprintln!("adh: failed to serialize output: {error}"),
    }
}
