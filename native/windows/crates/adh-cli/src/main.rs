mod installer;
mod installer_bundle;

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use adh_daemon::runtime::{
    data_root, dev_install_root, validate_dev_install_root, DEV_RUNTIME_MANIFEST_NAME,
};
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
    if should_run_native_python(&arguments) {
        return match run_native_python(&arguments[1..]) {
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

fn should_run_native_python(arguments: &[std::ffi::OsString]) -> bool {
    if arguments.first().and_then(|value| value.to_str()) != Some("python") {
        return false;
    }
    arguments.get(1).and_then(|value| value.to_str()) == Some("session")
        || arguments.iter().any(|value| {
            matches!(
                value.to_str(),
                Some("--code" | "--file" | "--session" | "--ephemeral")
            )
        })
}

fn should_run_embedded_adapter(arguments: &[std::ffi::OsString]) -> bool {
    match arguments.first().and_then(|value| value.to_str()) {
        Some("--version" | "doctor" | "start" | "stop" | "status") | None => false,
        Some("dev") => arguments
            .get(1)
            .and_then(|value| value.to_str())
            .is_some_and(|command| matches!(command, "run_python" | "smoke")),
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
    if !layout.is_development() && std::env::var_os("ADH_INSTALL_CHANNEL").is_none() {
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

fn run_native_python(arguments: &[std::ffi::OsString]) -> Result<NativePythonOutcome, CliFailure> {
    let arguments = arguments
        .iter()
        .filter(|argument| argument.as_os_str() != OsStr::new("--json"))
        .collect::<Vec<_>>();
    if arguments.first().and_then(|value| value.to_str()) == Some("session") {
        return run_native_python_session(&arguments[1..]);
    }

    let mut code = None;
    let mut file = None;
    let mut session_id = None;
    let mut ephemeral = false;
    let mut timeout_ms = 30_000_u64;
    let mut index = 0;
    while index < arguments.len() {
        let name = arguments[index]
            .to_str()
            .ok_or_else(|| CliFailure::usage("Python command arguments must be valid Unicode."))?;
        match name {
            "--code" | "--file" | "--session" | "--timeout-ms" => {
                let value = arguments
                    .get(index + 1)
                    .ok_or_else(|| CliFailure::usage(format!("{name} requires a value")))?;
                match name {
                    "--code" => code = Some(value.to_string_lossy().into_owned()),
                    "--file" => file = Some(value.as_os_str()),
                    "--session" => session_id = Some(value.to_string_lossy().into_owned()),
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
            "--ephemeral" => {
                ephemeral = true;
                index += 1;
            }
            _ => {
                return Err(CliFailure::usage(format!(
                    "unknown Python argument: {name}"
                )))
            }
        }
    }
    if code.is_some() == file.is_some() {
        return Err(CliFailure::usage(
            "exactly one of --code or --file is required for non-interactive execution",
        ));
    }
    if ephemeral && session_id.is_some() {
        return Err(CliFailure::usage(
            "--ephemeral and --session cannot be used together",
        ));
    }
    let code = match (code, file) {
        (Some(code), None) => code,
        (None, Some(path)) => fs::read_to_string(path)
            .map_err(|error| CliFailure::new("source_unavailable", error))?,
        _ => unreachable!(),
    };

    let temporary_session = if ephemeral {
        let value = daemon_request(
            "python.session.start",
            json!({
                "entry_adapter": "cli",
                "set_current": false,
            }),
        )?;
        Some(
            value
                .get("session_id")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    CliFailure::new("protocol_error", "session start returned no session_id")
                })?
                .to_owned(),
        )
    } else {
        None
    };
    let requested_session = temporary_session.as_ref().or(session_id.as_ref());
    if let Some(session_id) = session_id.as_ref() {
        daemon_request("session.attach", json!({"session_id": session_id}))?;
    }

    let result = daemon_request_with_timeout(
        "python.run",
        json!({
            "code": code,
            "session_id": requested_session,
            "timeout_ms": timeout_ms,
            "entry_adapter": "cli",
        }),
        timeout_ms.saturating_add(5_000) as u32,
    );
    if let Some(session_id) = temporary_session {
        let close_result =
            daemon_request("python.session.close", json!({"session_id": session_id}));
        if result.is_ok() {
            close_result?;
        }
    }
    let value = result?;
    let exit_code = match value.get("status").and_then(Value::as_str) {
        Some("ok") => 0,
        Some("timeout") => 124,
        _ => 1,
    };
    Ok(NativePythonOutcome { value, exit_code })
}

fn run_native_python_session(
    arguments: &[&std::ffi::OsString],
) -> Result<NativePythonOutcome, CliFailure> {
    let command = arguments
        .first()
        .and_then(|value| value.to_str())
        .ok_or_else(|| CliFailure::usage("missing python session command"))?;
    let value = match command {
        "start" if arguments.len() == 1 => daemon_request(
            "python.session.start",
            json!({"entry_adapter": "cli", "set_current": true}),
        )?,
        "current" if arguments.len() == 1 => daemon_request("python.session.current", json!({}))?,
        "list" if arguments.len() == 1 => daemon_request("python.session.list", json!({}))?,
        "use" if arguments.len() == 2 => {
            let session_id = arguments[1]
                .to_str()
                .ok_or_else(|| CliFailure::usage("session id must be valid Unicode"))?;
            daemon_request("python.session.use", json!({"session_id": session_id}))?
        }
        "reset" | "close" if arguments.len() <= 2 => {
            let Some(session_id) = resolve_session_argument(arguments.get(1).copied())? else {
                return Ok(NativePythonOutcome {
                    value: json!({"ok": true, "status": "no_current", "session_id": null}),
                    exit_code: 0,
                });
            };
            daemon_request(
                if command == "reset" {
                    "python.session.reset"
                } else {
                    "python.session.close"
                },
                json!({"session_id": session_id}),
            )?
        }
        _ => {
            return Err(CliFailure::usage(
                "usage: adh python session <start|current|list|use|reset|close> [session_id]",
            ))
        }
    };
    Ok(NativePythonOutcome {
        value,
        exit_code: 0,
    })
}

fn resolve_session_argument(
    argument: Option<&std::ffi::OsString>,
) -> Result<Option<String>, CliFailure> {
    if let Some(value) = argument {
        return value
            .to_str()
            .map(|value| Some(value.to_owned()))
            .ok_or_else(|| CliFailure::usage("session id must be valid Unicode"));
    }
    let current = daemon_request("python.session.current", json!({}))?;
    Ok(current
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::to_owned))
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
            _ => {}
        }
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
        layout.python_worker_path(),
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
        retry_sharing_violation(|| fs::remove_dir_all(&staging)).map_err(|error| {
            CliFailure::new(
                "install_stable_binaries",
                format!("remove stale staging directory: {error}"),
            )
        })?;
    }
    fs::create_dir_all(staging.join("symbols"))
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    for name in [
        "adh.exe",
        "adhd.exe",
        "adh-windows-driver.exe",
        "adh-python-worker.exe",
    ] {
        copy_required(&source.install_root.join(name), &staging.join(name))?;
    }
    copy_directory_required(
        &source.python_runtime_path(),
        &staging.join("python-runtime"),
    )?;
    copy_directory_required(&source.install_root.join("skills"), &staging.join("skills"))?;
    copy_required(
        &source.manifest_path,
        &staging.join(DEV_RUNTIME_MANIFEST_NAME),
    )?;
    for pdb in [
        "adh.pdb",
        "adhd.pdb",
        "adh_windows_driver.pdb",
        "adh_python_worker.pdb",
    ] {
        let source_pdb = source.install_root.join(pdb);
        if source_pdb.is_file() {
            fs::copy(&source_pdb, staging.join("symbols").join(pdb))
                .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
        }
    }
    let mut activate_into_existing = false;
    if destination.exists() {
        match retry_sharing_violation(|| fs::remove_dir_all(&destination)) {
            Ok(()) => {}
            Err(error)
                if matches!(error.raw_os_error(), Some(5) | Some(32))
                    && directory_is_empty(&destination)? =>
            {
                activate_into_existing = true;
            }
            Err(error) => {
                return Err(CliFailure::new(
                    "install_stable_binaries",
                    format!("remove previous install directory: {error}"),
                ));
            }
        }
    }
    if !activate_into_existing {
        fs::create_dir_all(&destination)
            .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    }
    activate_staging_contents(&staging, &destination)?;
    start_daemon()?;
    doctor()
}

fn retry_sharing_violation(mut operation: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    const ATTEMPTS: usize = 40;
    for attempt in 0..ATTEMPTS {
        match operation() {
            Ok(()) => return Ok(()),
            Err(error) if error.raw_os_error() == Some(32) && attempt + 1 < ATTEMPTS => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("the retry loop always returns on its final attempt")
}

fn directory_is_empty(path: &Path) -> Result<bool, CliFailure> {
    fs::read_dir(path)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?
        .next()
        .transpose()
        .map(|entry| entry.is_none())
        .map_err(|error| CliFailure::new("install_stable_binaries", error))
}

fn activate_staging_contents(staging: &Path, destination: &Path) -> Result<(), CliFailure> {
    let entries = fs::read_dir(staging)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    for entry in entries {
        let source = entry.path();
        let target = destination.join(entry.file_name());
        retry_sharing_violation(|| fs::rename(&source, &target)).map_err(|error| {
            CliFailure::new(
                "install_stable_binaries",
                format!("activate staged payload {}: {error}", source.display()),
            )
        })?;
    }
    retry_sharing_violation(|| fs::remove_dir(staging)).map_err(|error| {
        CliFailure::new(
            "install_stable_binaries",
            format!("remove activated staging directory: {error}"),
        )
    })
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

fn copy_directory_required(source: &Path, destination: &Path) -> Result<(), CliFailure> {
    if !source.is_dir() {
        return Err(CliFailure::new(
            "install_stable_binaries",
            format!(
                "required runtime directory is missing: {}",
                source.display()
            ),
        ));
    }
    fs::create_dir_all(destination)
        .map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    for entry in
        fs::read_dir(source).map_err(|error| CliFailure::new("install_stable_binaries", error))?
    {
        let entry = entry.map_err(|error| CliFailure::new("install_stable_binaries", error))?;
        let target = destination.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|error| CliFailure::new("install_stable_binaries", error))?
            .is_dir()
        {
            copy_directory_required(&entry.path(), &target)?;
        } else {
            copy_required(&entry.path(), &target)?;
        }
    }
    Ok(())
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
    let development = layout.is_development();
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
        mode: if development {
            DoctorMode::Dev
        } else {
            DoctorMode::Release
        },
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
                    "pipe_name": session.as_ref().map(|value| value.pipe_name(development)),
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
    DaemonClient::new(&session, manifest.identity(), layout.is_development())
        .with_timeout(timeout_ms)
        .request(method, params)
        .map_err(map_client_error)
}

fn installed_layout() -> Result<InstallLayout, CliFailure> {
    if let Ok(current) = InstallLayout::from_current_executable() {
        if !current.is_development() {
            return Ok(current);
        }
    }
    let install_root =
        dev_install_root().map_err(|error| CliFailure::new("install_stable_binaries", error))?;
    let manifest_path = install_root.join(DEV_RUNTIME_MANIFEST_NAME);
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

fn install_channel(layout: &InstallLayout) -> InstallChannel {
    if layout.is_development() {
        return InstallChannel::Dev;
    }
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
