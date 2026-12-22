mod installer;
mod installer_bundle;

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use adh_daemon::runtime::data_root;
use adh_daemon::{
    named_pipe_access_was_denied, ClientError, DaemonClient, DataRoot, InstallLayout,
    RuntimeManifest,
};
use adh_protocol::{
    DoctorIssue, DoctorMode, DoctorReport, InstallChannel, InstallIdentity, IssueSeverity, Platform,
};
use adh_windows_bindings::{
    current_process_security, current_session_identity, install_crash_handler, process_is_running,
    spawn_process_no_inherit,
};
use serde_json::{json, Value};

const SANDBOX_IPC_DENIED: &str = "sandbox_ipc_denied";
const SANDBOX_IPC_RECOVERY: &str = "use_registered_mcp_or_run_cli_outside_sandbox";
const DAEMON_UNAVAILABLE_RECOVERY: &str = "start_daemon";

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    if is_installer_host() {
        return installer::run(arguments);
    }
    let crash_root = data_root()
        .map(|root| root.join("crash"))
        .unwrap_or_else(|_| std::env::temp_dir().join("ADH-crash"));
    install_crash_handler("adh", &crash_root);
    if should_run_native_execution(&arguments) {
        return match run_native_execution(&arguments) {
            Ok(outcome) => {
                print_json(&outcome.value);
                ExitCode::from(outcome.exit_code)
            }
            Err(error) => {
                print_json(&json!({
                    "ok": false,
                    "error": error.code,
                    "message": error.message,
                    "recovery": error.recovery
                }));
                ExitCode::from(error.exit_code)
            }
        };
    }
    if should_run_embedded_adapter(&arguments) {
        if arguments.first().and_then(|value| value.to_str()) == Some("mcp") {
            if let Err(error) = start_daemon() {
                print_json(&json!({
                    "ok": false,
                    "error": error.code,
                    "message": error.message,
                    "recovery": error.recovery
                }));
                return ExitCode::from(error.exit_code);
            }
        }
        return match run_embedded_adapter(&arguments) {
            Ok(code) => ExitCode::from(code),
            Err(error) => {
                print_json(
                    &json!({"ok": false, "error": "python_execution_service_not_staged", "message": error.to_string()}),
                );
                ExitCode::FAILURE
            }
        };
    }
    match run(arguments) {
        Ok(value) => {
            print_json(&value);
            ExitCode::SUCCESS
        }
        Err(error) => {
            print_json(&json!({
                "ok": false,
                "error": error.code,
                "message": error.message,
                "recovery": error.recovery
            }));
            ExitCode::from(error.exit_code)
        }
    }
}

fn is_installer_host() -> bool {
    let installer_name = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_stem()
                .map(|value| value.to_string_lossy().to_ascii_lowercase())
        })
        .is_some_and(|name| name.contains("installer") || name.contains("uninstall"));
    installer_name || installer_bundle::EmbeddedBundle::open_current().is_ok()
}

fn should_run_native_execution(arguments: &[std::ffi::OsString]) -> bool {
    arguments
        .first()
        .and_then(|value| value.to_str())
        .is_some_and(|command| {
            matches!(
                command,
                "start_session" | "run_python" | "reset_python" | "close_session"
            )
        })
}

fn should_run_embedded_adapter(arguments: &[std::ffi::OsString]) -> bool {
    match arguments.first().and_then(|value| value.to_str()) {
        Some(
            "--version" | "doctor" | "start" | "stop" | "status" | "windows" | "start_session"
            | "run_python" | "reset_python" | "close_session",
        )
        | None => false,
        Some(_) => true,
    }
}

fn run_embedded_adapter(arguments: &[std::ffi::OsString]) -> io::Result<u8> {
    let layout = InstallLayout::from_current_executable()?;
    let python = layout.python_runtime_path().join("python.exe");
    if !python.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("embedded Python is missing: {}", python.display()),
        ));
    }
    let bootstrap = "import os,sys;sys.path.insert(0,os.path.join(os.path.dirname(sys.executable),'base-packages'));from adh.cli import main;main()";
    let mut command = std::process::Command::new(python);
    command.arg("-I").arg("-c").arg(bootstrap).args(arguments);
    command.env("ADH_INSTALL_ROOT", &layout.install_root);
    if std::env::var_os("ADH_INSTALL_CHANNEL").is_none() {
        command.env("ADH_INSTALL_CHANNEL", layout.release_install_channel());
    }
    for name in [
        "PYTHONHOME",
        "PYTHONPATH",
        "PYTHONUSERBASE",
        "VIRTUAL_ENV",
        "CONDA_PREFIX",
        "CONDA_DEFAULT_ENV",
    ] {
        command.env_remove(name);
    }
    let status = command
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONSAFEPATH", "1")
        .status()?;
    Ok(status.code().unwrap_or(1).clamp(0, 255) as u8)
}

struct CliFailure {
    code: String,
    message: String,
    recovery: Option<String>,
    exit_code: u8,
}

struct NativePythonOutcome {
    value: Value,
    exit_code: u8,
}

impl CliFailure {
    fn new(code: &str, error: impl std::fmt::Display) -> Self {
        Self {
            code: code.to_owned(),
            message: error.to_string(),
            recovery: None,
            exit_code: 1,
        }
    }

    fn with_recovery(mut self, recovery: &str) -> Self {
        self.recovery = Some(recovery.to_owned());
        self
    }

    fn usage(error: impl std::fmt::Display) -> Self {
        Self {
            code: "invalid_argument".to_owned(),
            message: error.to_string(),
            recovery: None,
            exit_code: 2,
        }
    }
}

fn run_native_execution(
    arguments: &[std::ffi::OsString],
) -> Result<NativePythonOutcome, CliFailure> {
    let arguments = arguments
        .iter()
        .filter(|argument| argument.as_os_str() != OsStr::new("--json"))
        .collect::<Vec<_>>();
    let command = arguments
        .first()
        .and_then(|value| value.to_str())
        .ok_or_else(|| CliFailure::usage("missing execution command"))?;
    if command == "start_session" {
        if arguments.len() != 1 {
            return Err(CliFailure::usage("start_session does not accept arguments"));
        }
        let value = daemon_request(
            "python.session.start",
            json!({"entry_adapter": "cli", "set_current": true}),
        )?;
        return Ok(NativePythonOutcome {
            value,
            exit_code: 0,
        });
    }
    if matches!(command, "reset_python" | "close_session") {
        let session_id = parse_optional_session_id(&arguments[1..])?;
        let session_id = resolve_or_start_session(session_id.as_deref())?;
        if session_id.is_empty() {
            return Err(CliFailure::new(
                "protocol_error",
                "session start returned an empty session_id",
            ));
        }
        let value = daemon_request(
            if command == "reset_python" {
                "python.session.reset"
            } else {
                "python.session.close"
            },
            json!({"session_id": session_id}),
        )?;
        return Ok(NativePythonOutcome {
            value,
            exit_code: 0,
        });
    }

    let mut code = None;
    let mut file = None;
    let mut from_stdin = false;
    let mut session_id = None;
    let mut timeout_ms = 30_000_u64;
    let mut index = 1;
    while index < arguments.len() {
        let name = arguments[index]
            .to_str()
            .ok_or_else(|| CliFailure::usage("Python command arguments must be valid Unicode."))?;
        match name {
            "--stdin" => {
                if from_stdin {
                    return Err(CliFailure::usage("--stdin may only be supplied once"));
                }
                from_stdin = true;
                index += 1;
            }
            "--code" | "--file" | "--session-id" | "--timeout-ms" => {
                let value = arguments
                    .get(index + 1)
                    .ok_or_else(|| CliFailure::usage(format!("{name} requires a value")))?;
                match name {
                    "--code" => code = Some(value.to_string_lossy().into_owned()),
                    "--file" => file = Some(value.as_os_str()),
                    "--session-id" => session_id = Some(value.to_string_lossy().into_owned()),
                    "--timeout-ms" => {
                        timeout_ms = value
                            .to_str()
                            .ok_or_else(|| CliFailure::usage("--timeout-ms must be an integer"))?
                            .parse::<u64>()
                            .map_err(|_| {
                                CliFailure::usage("--timeout-ms must be a positive integer")
                            })?;
                        if timeout_ms == 0 || timeout_ms > u64::from(u32::MAX - 5_000) {
                            return Err(CliFailure::usage("--timeout-ms is out of range"));
                        }
                    }
                    _ => unreachable!(),
                }
                index += 2;
            }
            _ => {
                return Err(CliFailure::usage(format!(
                    "unknown Python argument: {name}"
                )))
            }
        }
    }
    let source_count =
        usize::from(code.is_some()) + usize::from(file.is_some()) + usize::from(from_stdin);
    if source_count != 1 {
        return Err(CliFailure::usage(
            "exactly one of --code, --file, or --stdin is required for non-interactive execution",
        ));
    }
    let code = match (code, file, from_stdin) {
        (Some(code), None, false) if code != "-" => strip_utf8_bom(&code),
        (Some(_), None, false) | (None, None, true) => read_utf8_stdin()?,
        (None, Some(path), false) => {
            let content = fs::read_to_string(path)
                .map_err(|error| CliFailure::new("source_unavailable", error))?;
            strip_utf8_bom(&content)
        }
        _ => unreachable!(),
    };

    let requested_session = resolve_or_start_session(session_id.as_deref())?;

    let value = daemon_request_with_timeout(
        "python.run",
        json!({
            "code": code,
            "session_id": requested_session,
            "timeout_ms": timeout_ms,
            "entry_adapter": "cli",
        }),
        timeout_ms.saturating_add(5_000) as u32,
    )?;
    let exit_code = match value.get("status").and_then(Value::as_str) {
        Some("ok") => 0,
        Some("timeout") => 124,
        _ => 1,
    };
    Ok(NativePythonOutcome { value, exit_code })
}

fn strip_utf8_bom(text: &str) -> String {
    text.strip_prefix('\u{feff}').unwrap_or(text).to_owned()
}

fn read_utf8_stdin() -> Result<String, CliFailure> {
    let mut raw = Vec::new();
    io::stdin()
        .read_to_end(&mut raw)
        .map_err(|error| CliFailure::new("source_unavailable", error))?;
    let text = String::from_utf8(raw).map_err(|error| {
        CliFailure::new(
            "source_unavailable",
            format!("stdin must be valid UTF-8: {error}"),
        )
    })?;
    Ok(strip_utf8_bom(&text))
}

fn parse_optional_session_id(
    arguments: &[&std::ffi::OsString],
) -> Result<Option<String>, CliFailure> {
    if arguments.is_empty() {
        return Ok(None);
    }
    if arguments.len() != 2 || arguments[0].as_os_str() != OsStr::new("--session-id") {
        return Err(CliFailure::usage("expected optional --session-id <id>"));
    }
    arguments[1]
        .to_str()
        .map(|value| Some(value.to_owned()))
        .ok_or_else(|| CliFailure::usage("session id must be valid Unicode"))
}

fn resolve_or_start_session(session_id: Option<&str>) -> Result<String, CliFailure> {
    if let Some(session_id) = session_id {
        daemon_request("session.attach", json!({"session_id": session_id}))?;
        return Ok(session_id.to_owned());
    }
    let current = daemon_request("python.session.current", json!({}))?;
    if let Some(session_id) = current.get("session_id").and_then(Value::as_str) {
        return Ok(session_id.to_owned());
    }
    let started = daemon_request(
        "python.session.start",
        json!({"entry_adapter": "cli", "set_current": true}),
    )?;
    started
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| CliFailure::new("protocol_error", "session start returned no session_id"))
}

fn run(arguments: Vec<std::ffi::OsString>) -> Result<Value, CliFailure> {
    let arguments = arguments
        .into_iter()
        .filter(|argument| argument != OsStr::new("--json"))
        .collect::<Vec<_>>();
    if arguments.as_slice() == [OsStr::new("--version")] {
        let layout = InstallLayout::from_current_executable()
            .map_err(|error| CliFailure::new("install_identity_unavailable", error))?;
        let manifest = RuntimeManifest::load(&layout.manifest_path)
            .map_err(|error| CliFailure::new("install_identity_unavailable", error))?;
        return Ok(json!({
            "adh_version": env!("CARGO_PKG_VERSION"),
            "runtime_id": manifest.runtime_id,
        }));
    }
    if let Some(command) = arguments.first().and_then(|value| value.to_str()) {
        match command {
            "doctor" => return doctor(),
            "start" => return start_daemon(),
            "stop" => return stop_daemon(),
            "status" => return daemon_request("daemon.status", json!({})),
            "windows" => return handle_windows(&arguments[1..]),
            _ => {}
        }
    }
    Err(CliFailure::usage("unknown ADH command"))
}

fn handle_windows(arguments: &[std::ffi::OsString]) -> Result<Value, CliFailure> {
    match arguments.first().and_then(|value| value.to_str()) {
        Some("stop-if-idle") if arguments.len() == 1 => {
            let result = daemon_request("daemon.stop_if_idle", json!({}))?;
            let pid = result
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|pid| *pid != 0)
                .ok_or_else(|| CliFailure::new("protocol_error", "Missing daemon PID"))?;
            wait_for_exit(pid)?;
            Ok(json!({"ok": true, "result": result}))
        }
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
                "pipe_name": session.pipe_name(),
                "acl": format!("D:P(A;;GA;;;{})", session.user_sid),
                "steps": ["adh stop", "adh start"],
                "requires_admin": false
            }))
        }
        Some("repair-path") => installer::repair_current_install_path()
            .map_err(|error| CliFailure::new("install_path_update_failed", error)),
        _ => Err(CliFailure::new(
            "invalid_argument",
            "unknown Windows command",
        )),
    }
}

fn start_daemon() -> Result<Value, CliFailure> {
    match daemon_request("daemon.status", json!({})) {
        Ok(status) => {
            return Ok(json!({"ok": true, "already_running": true, "status": status}));
        }
        Err(error) if error.code == SANDBOX_IPC_DENIED => return Err(error),
        Err(_) => {}
    }
    let layout = installed_layout()?;
    let data = DataRoot::initialize(layout.data_root.clone())
        .map_err(|error| CliFailure::new("start_daemon", error))?;
    // The daemon, driver, and desktop applications they launch must never
    // inherit the immutable install payload as their working directory. A
    // long-lived application such as Windows 11 Notepad would otherwise keep
    // the empty payload directory locked after ADH is stopped.
    spawn_process_no_inherit(&layout.daemon_path(), data.root())
        .map_err(|error| CliFailure::new("start_daemon", error))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match daemon_request("daemon.status", json!({})) {
            Ok(status) => {
                return Ok(json!({"ok": true, "already_running": false, "status": status}));
            }
            Err(error) if error.code == SANDBOX_IPC_DENIED => return Err(error),
            Err(_) => {}
        }
        if Instant::now() >= deadline {
            return Err(CliFailure::new(
                "daemon_unavailable",
                "daemon did not become reachable before timeout",
            )
            .with_recovery(DAEMON_UNAVAILABLE_RECOVERY));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_exit(pid: u32) -> Result<(), CliFailure> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_is_running(pid).map_err(|error| CliFailure::new("stop_daemon", error))? {
        if Instant::now() >= deadline {
            return Err(CliFailure::new(
                "stop_daemon",
                "daemon did not exit before timeout",
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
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
                wait_for_exit(pid)?;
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
        Err(error)
            if matches!(
                error.code.as_str(),
                "daemon_unavailable" | SANDBOX_IPC_DENIED
            ) =>
        {
            fallback_doctor(error)
        }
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
    let session = current_session_identity().ok();
    let process_security = current_process_security().ok();
    let sandbox_denied = error.code == SANDBOX_IPC_DENIED;
    let issue_code = error.code.clone();
    let connection_error = error.message.clone();
    let recovery = error.recovery.clone().unwrap_or_else(|| {
        if sandbox_denied {
            SANDBOX_IPC_RECOVERY.into()
        } else {
            DAEMON_UNAVAILABLE_RECOVERY.into()
        }
    });
    let issue_message = if sandbox_denied {
        format!(
            "The current host token was denied access to the ADH named pipe. Use the registered ADH MCP tools or run the CLI outside the host sandbox; do not weaken the pipe ACL. OS error: {}",
            error.message
        )
    } else {
        error.message
    };
    serde_json::to_value(DoctorReport {
        adh_version: manifest.adh_version,
        platform: Platform::Windows,
        mode: DoctorMode::Release,
        ready: false,
        issues: vec![DoctorIssue {
            code: issue_code,
            severity: IssueSeverity::Error,
            message: issue_message,
            recovery: Some(recovery.clone()),
        }],
        next_action: Some(recovery),
        install: InstallIdentity {
            install_channel: install_channel(&layout),
            install_root: layout.install_root.display().to_string(),
            runtime_id: manifest.runtime_id,
        },
        platform_details: [
            (
                "ipc".into(),
                json!({
                    "reachable": false,
                    "transport": "windows_named_pipe",
                    "pipe_name": session.as_ref().map(|value| value.pipe_name()),
                    "access_denied": sandbox_denied,
                    "connection_error": connection_error,
                }),
            ),
            (
                "client_identity".into(),
                json!({
                    "user_sid": session.as_ref().map(|value| &value.user_sid),
                    "terminal_session_id": session.as_ref().map(|value| value.terminal_session_id),
                    "window_station": session.as_ref().map(|value| &value.window_station),
                    "desktop": session.as_ref().map(|value| &value.desktop),
                    "interactive": session.as_ref().map(|value| value.interactive),
                    "integrity": process_security.as_ref().map(|value| &value.integrity),
                    "elevated": process_security.as_ref().map(|value| value.elevated),
                }),
            ),
        ]
        .into_iter()
        .collect(),
    })
    .map_err(|source| CliFailure::new("serialization_failed", source))
}

fn daemon_request(method: &str, params: Value) -> Result<Value, CliFailure> {
    daemon_request_with_timeout(method, params, 5_000)
}

fn daemon_request_with_timeout(
    method: &str,
    params: Value,
    timeout_ms: u32,
) -> Result<Value, CliFailure> {
    let layout = installed_layout().or_else(|_| {
        InstallLayout::from_current_executable()
            .map_err(|error| CliFailure::new("install_stable_binaries", error))
    })?;
    let manifest = RuntimeManifest::load(&layout.manifest_path)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let session =
        current_session_identity().map_err(|error| CliFailure::new("permission_denied", error))?;
    DaemonClient::new(&session, manifest.identity())
        .with_timeout(timeout_ms)
        .request(method, params)
        .map_err(map_client_error)
}

fn installed_layout() -> Result<InstallLayout, CliFailure> {
    InstallLayout::from_current_executable()
        .map_err(|error| CliFailure::new("install_stable_binaries", error))
}

fn install_channel(layout: &InstallLayout) -> InstallChannel {
    match std::env::var("ADH_INSTALL_CHANNEL").as_deref() {
        Ok("windows_npm") => InstallChannel::WindowsNpm,
        Ok("windows_installer") => InstallChannel::WindowsInstaller,
        _ => match layout.release_install_channel().as_str() {
            "windows_npm" => InstallChannel::WindowsNpm,
            "windows_installer" => InstallChannel::WindowsInstaller,
            _ => InstallChannel::WindowsZip,
        },
    }
}

fn map_client_error(error: ClientError) -> CliFailure {
    match error {
        ClientError::Remote(error) => CliFailure {
            code: error.code,
            message: error.message,
            recovery: error.recovery,
            exit_code: 1,
        },
        ClientError::Io(error) if named_pipe_access_was_denied(&error) => CliFailure::new(
            SANDBOX_IPC_DENIED,
            format!("ADH named-pipe access was denied: {error}"),
        )
        .with_recovery(SANDBOX_IPC_RECOVERY),
        ClientError::Io(error) => {
            CliFailure::new("daemon_unavailable", error).with_recovery(DAEMON_UNAVAILABLE_RECOVERY)
        }
        ClientError::Protocol(message) => CliFailure::new("protocol_error", message),
    }
}

fn print_json(value: &Value) {
    match serde_json::to_string_pretty(value) {
        Ok(payload) => println!("{payload}"),
        Err(error) => eprintln!("adh: failed to serialize output: {error}"),
    }
}
