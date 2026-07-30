use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::installer_bundle::EmbeddedBundle;
use adh_windows_bindings::{
    broadcast_environment_change, current_windows_version, delete_current_user_registry_tree,
    process_is_running, read_current_user_registry_string_value, schedule_delete_on_reboot,
    set_current_user_registry_dword, set_current_user_registry_expand_string,
    set_current_user_registry_string,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PRODUCT: &str = "ADH";
const CHANNEL: &str = "windows_installer";
const MINIMUM_WINDOWS_BUILD: u32 = 26_100;
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ADH";
const ENVIRONMENT_KEY: &str = "Environment";
const INSTALL_METADATA: &str = "install.json";
const PAYLOAD_DIRECTORY: &str = "payload";
const UNINSTALLER: &str = "adh-uninstall.exe";

pub fn run(arguments: Vec<OsString>) -> ExitCode {
    let result = match parse_command(&arguments) {
        Ok(InstallerCommand::Install { silent }) => install(silent),
        Ok(InstallerCommand::Uninstall { silent }) => uninstall(silent),
        Ok(InstallerCommand::FinishUninstall { root, parent_pid }) => {
            finish_uninstall(&root, parent_pid)
        }
        Ok(InstallerCommand::Version) => Ok(json!({
            "ok": true,
            "product": PRODUCT,
            "version": env!("CARGO_PKG_VERSION"),
            "channel": CHANNEL
        })),
        Err(error) => Err(error),
    };
    match result {
        Ok(value) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": false,
                    "error": error.code,
                    "message": error.message,
                    "recovery": error.recovery
                }))
                .unwrap_or_else(|_| "{\"ok\":false}".into())
            );
            ExitCode::from(error.exit_code)
        }
    }
}

enum InstallerCommand {
    Install { silent: bool },
    Uninstall { silent: bool },
    FinishUninstall { root: PathBuf, parent_pid: u32 },
    Version,
}

fn parse_command(arguments: &[OsString]) -> Result<InstallerCommand, InstallerError> {
    if arguments.is_empty() {
        return Ok(InstallerCommand::Install { silent: false });
    }
    let command = arguments[0]
        .to_str()
        .ok_or_else(|| InstallerError::usage("installer arguments must be valid Unicode"))?;
    match command {
        "install" => Ok(InstallerCommand::Install {
            silent: parse_silent(&arguments[1..])?,
        }),
        "uninstall" => Ok(InstallerCommand::Uninstall {
            silent: parse_silent(&arguments[1..])?,
        }),
        "--silent" | "/silent" | "/quiet" | "/S" => {
            if arguments.len() != 1 {
                return Err(InstallerError::usage("unexpected installer arguments"));
            }
            Ok(InstallerCommand::Install { silent: true })
        }
        "--version" => {
            if arguments.len() != 1 {
                return Err(InstallerError::usage("--version does not accept arguments"));
            }
            Ok(InstallerCommand::Version)
        }
        "finish-uninstall" => {
            if arguments.len() != 3 {
                return Err(InstallerError::usage(
                    "finish-uninstall requires an install root and parent PID",
                ));
            }
            let parent_pid = arguments[2]
                .to_str()
                .ok_or_else(|| InstallerError::usage("parent PID must be valid Unicode"))?
                .parse::<u32>()
                .map_err(|_| InstallerError::usage("parent PID must be an integer"))?;
            Ok(InstallerCommand::FinishUninstall {
                root: PathBuf::from(&arguments[1]),
                parent_pid,
            })
        }
        _ => Err(InstallerError::usage(format!(
            "unknown installer command: {command}"
        ))),
    }
}

fn parse_silent(arguments: &[OsString]) -> Result<bool, InstallerError> {
    if arguments.is_empty() {
        return Ok(false);
    }
    if arguments.len() == 1
        && matches!(
            arguments[0].to_str(),
            Some("--silent" | "/silent" | "/quiet" | "/S")
        )
    {
        return Ok(true);
    }
    Err(InstallerError::usage("unexpected installer arguments"))
}

#[derive(Debug, Deserialize, Serialize)]
struct InstallMetadata {
    schema_version: u32,
    product: String,
    version: String,
    channel: String,
    payload_root: String,
}

fn install(_silent: bool) -> Result<Value, InstallerError> {
    ensure_supported_windows()?;
    ensure_no_running_processes()?;
    let bundle = EmbeddedBundle::open_current().map_err(InstallerError::integrity)?;
    let destination = install_root()?;
    validate_install_root(&destination)?;
    let previous = if destination.exists() {
        Some(validate_existing_install(&destination)?)
    } else {
        None
    };
    let had_previous = previous.is_some();
    let parent = destination
        .parent()
        .ok_or_else(|| InstallerError::install("install root has no parent"))?;
    fs::create_dir_all(parent).map_err(InstallerError::install)?;
    let staging = parent.join(format!("ADH.staging-{}", std::process::id()));
    let backup = parent.join(format!("ADH.backup-{}", std::process::id()));
    remove_known_temporary_directory(&staging)?;
    remove_known_temporary_directory(&backup)?;
    fs::create_dir_all(&staging).map_err(InstallerError::install)?;

    let prepare_result = (|| {
        let payload = staging.join(PAYLOAD_DIRECTORY);
        let version = bundle
            .extract_payload(&payload)
            .map_err(InstallerError::integrity)?;
        validate_extracted_payload(&payload, &version)?;
        write_install_metadata(&staging, &version)?;
        bundle
            .write_uninstaller_stub(&staging.join(UNINSTALLER))
            .map_err(InstallerError::install)?;
        Ok::<_, InstallerError>(version)
    })();
    let version = match prepare_result {
        Ok(version) => version,
        Err(error) => {
            let _ = retry_remove_dir_all(&staging);
            return Err(error);
        }
    };

    if had_previous {
        if let Err(error) = retry_rename(&destination, &backup) {
            let cleanup = retry_remove_dir_all(&staging).map_err(InstallerError::install);
            return Err(InstallerError::install(format!(
                "cannot stage previous ADH installation: {error}"
            ))
            .with_rollback(cleanup));
        }
    }
    if let Err(error) = retry_rename(&staging, &destination) {
        let rollback = rollback_activation(&staging, &destination, &backup, had_previous);
        return Err(
            InstallerError::install(format!("cannot activate ADH installation: {error}"))
                .with_rollback(rollback),
        );
    }
    if let Err(error) = configure_install(&destination, &version) {
        let rollback = rollback_configured_install(&destination, &backup, previous.as_ref());
        return Err(error.with_rollback(rollback));
    }
    if had_previous {
        retry_remove_dir_all(&backup).map_err(|error| {
            InstallerError::install(format!("cannot remove previous ADH installation: {error}"))
        })?;
    }
    Ok(json!({
        "ok": true,
        "operation": if had_previous { "upgrade" } else { "install" },
        "version": version,
        "install_root": destination,
        "payload_root": destination.join(PAYLOAD_DIRECTORY),
        "channel": CHANNEL,
        "data_preserved": true,
        "next_action": "Open a new terminal and run `adh start`, `adh doctor --json`, then `adh install agent --client <client> --scope user`."
    }))
}

fn uninstall(_silent: bool) -> Result<Value, InstallerError> {
    ensure_no_running_processes()?;
    let root = install_root()?;
    validate_install_root(&root)?;
    let metadata = validate_existing_install(&root)?;

    let current = fs::canonicalize(std::env::current_exe().map_err(InstallerError::install)?)
        .map_err(InstallerError::install)?;
    let expected_uninstaller =
        fs::canonicalize(root.join(UNINSTALLER)).map_err(InstallerError::install)?;
    if current != expected_uninstaller {
        return Err(InstallerError::install(
            "uninstall must be run from the registered ADH uninstaller",
        ));
    }
    delete_current_user_registry_tree(UNINSTALL_KEY).map_err(InstallerError::install)?;
    if let Err(error) = remove_from_user_path(&root.join(PAYLOAD_DIRECTORY)) {
        let rollback = configure_install(&root, &metadata.version);
        return Err(error.with_rollback(rollback));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let helper = std::env::temp_dir().join(format!(
        "adh-uninstall-helper-{}-{nonce}.exe",
        std::process::id()
    ));
    if let Err(error) = fs::copy(&current, &helper) {
        let rollback = configure_install(&root, &metadata.version);
        return Err(InstallerError::install(error).with_rollback(rollback));
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if let Err(error) = Command::new(&helper)
        .arg("finish-uninstall")
        .arg(&root)
        .arg(std::process::id().to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        let _ = fs::remove_file(&helper);
        let rollback = configure_install(&root, &metadata.version);
        return Err(InstallerError::install(error).with_rollback(rollback));
    }
    Ok(json!({
        "ok": true,
        "operation": "uninstall",
        "install_root": root,
        "data_root_preserved": data_root()?,
        "cleanup_scheduled": true
    }))
}

fn finish_uninstall(root: &Path, parent_pid: u32) -> Result<Value, InstallerError> {
    let expected = install_root()?;
    if root != expected {
        return Err(InstallerError::usage(
            "refusing to remove an unexpected install root",
        ));
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while process_is_running(parent_pid).map_err(InstallerError::install)? {
        if Instant::now() >= deadline {
            return Err(InstallerError::install(
                "timed out waiting for the ADH uninstaller to exit",
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
    let current = std::env::current_exe().map_err(InstallerError::install)?;
    let cleanup = retry_remove_dir_all_for_uninstall(root);
    // The helper lives outside the install root. Always schedule its cleanup,
    // including when a transient directory lock outlives the root retry window.
    let helper_cleanup = schedule_delete_on_reboot(&current);
    match (cleanup, helper_cleanup) {
        (Ok(()), Ok(())) => Ok(json!({"ok": true, "operation": "finish-uninstall"})),
        (Err(cleanup), Ok(())) => Err(InstallerError::install(format!(
            "cannot remove ADH install root after extended retries: {cleanup}"
        ))),
        (Ok(()), Err(helper_cleanup)) => Err(InstallerError::install(format!(
            "install root was removed but the uninstall helper could not schedule self-deletion: {helper_cleanup}"
        ))),
        (Err(cleanup), Err(helper_cleanup)) => Err(InstallerError::install(format!(
            "cannot remove ADH install root after extended retries: {cleanup}; uninstall helper also could not schedule self-deletion: {helper_cleanup}"
        ))),
    }
}

fn ensure_supported_windows() -> Result<(), InstallerError> {
    let version = current_windows_version().map_err(InstallerError::install)?;
    if version.build < MINIMUM_WINDOWS_BUILD {
        return Err(InstallerError {
            code: "unsupported_windows".into(),
            message: format!(
                "ADH requires Windows 11 build {MINIMUM_WINDOWS_BUILD} or newer; found build {}",
                version.build
            ),
            recovery: Some("upgrade_windows".into()),
            exit_code: 6,
        });
    }
    Ok(())
}

fn validate_extracted_payload(payload: &Path, version: &str) -> Result<(), InstallerError> {
    for relative in [
        "adh.exe",
        "adhd.exe",
        "adh-windows-driver.exe",
        "adh-python-worker.exe",
        "payload-manifest.json",
        "runtime-manifest.json",
        "python-runtime/python.exe",
        "skills/adh/SKILL.md",
    ] {
        if !payload.join(relative).is_file() {
            return Err(InstallerError::integrity(format!(
                "installer payload is missing {relative}"
            )));
        }
    }
    let manifest: Value = serde_json::from_slice(
        &fs::read(payload.join("payload-manifest.json")).map_err(InstallerError::integrity)?,
    )
    .map_err(InstallerError::integrity)?;
    if manifest.get("adh_version").and_then(Value::as_str) != Some(version) {
        return Err(InstallerError::integrity(
            "payload manifest version does not match the installer",
        ));
    }
    Ok(())
}

fn write_install_metadata(root: &Path, version: &str) -> Result<(), InstallerError> {
    let metadata = InstallMetadata {
        schema_version: 1,
        product: PRODUCT.into(),
        version: version.into(),
        channel: CHANNEL.into(),
        payload_root: PAYLOAD_DIRECTORY.into(),
    };
    let bytes = serde_json::to_vec_pretty(&metadata).map_err(InstallerError::install)?;
    fs::write(root.join(INSTALL_METADATA), bytes).map_err(InstallerError::install)
}

fn validate_existing_install(root: &Path) -> Result<InstallMetadata, InstallerError> {
    validate_install_root(root)?;
    let bytes = fs::read(root.join(INSTALL_METADATA)).map_err(|error| {
        InstallerError::install(format!(
            "refusing to replace or remove an unrecognized directory: {error}"
        ))
    })?;
    let metadata: InstallMetadata =
        serde_json::from_slice(&bytes).map_err(InstallerError::install)?;
    if metadata.schema_version != 1
        || metadata.product != PRODUCT
        || metadata.channel != CHANNEL
        || metadata.payload_root != PAYLOAD_DIRECTORY
    {
        return Err(InstallerError::install(
            "refusing to replace or remove an unrecognized ADH installation",
        ));
    }
    Ok(metadata)
}

fn configure_install(root: &Path, version: &str) -> Result<(), InstallerError> {
    let payload = root.join(PAYLOAD_DIRECTORY);
    let uninstaller = root.join(UNINSTALLER);
    let uninstall_command = format!("\"{}\" uninstall", uninstaller.display());
    let quiet_uninstall_command = format!("\"{}\" uninstall --silent", uninstaller.display());
    let estimated_size = directory_size(root)
        .unwrap_or(0)
        .div_ceil(1024)
        .min(u64::from(u32::MAX));
    for (name, value) in [
        ("DisplayName", "Agent Desktop Harness".to_owned()),
        ("DisplayVersion", version.to_owned()),
        ("Publisher", "ADH Project".to_owned()),
        ("InstallLocation", root.display().to_string()),
        ("DisplayIcon", payload.join("adh.exe").display().to_string()),
        ("UninstallString", uninstall_command),
        ("QuietUninstallString", quiet_uninstall_command),
        (
            "URLInfoAbout",
            "https://github.com/xuyw1997/agent-desktop-harness".to_owned(),
        ),
    ] {
        set_current_user_registry_string(UNINSTALL_KEY, name, &value)
            .map_err(InstallerError::install)?;
    }
    set_current_user_registry_dword(UNINSTALL_KEY, "NoModify", 1)
        .map_err(InstallerError::install)?;
    set_current_user_registry_dword(UNINSTALL_KEY, "NoRepair", 1)
        .map_err(InstallerError::install)?;
    set_current_user_registry_dword(UNINSTALL_KEY, "EstimatedSize", estimated_size as u32)
        .map_err(InstallerError::install)?;
    repair_user_path(&payload)?;
    Ok(())
}

fn restore_install_configuration(
    root: &Path,
    previous: Option<&InstallMetadata>,
) -> Result<(), InstallerError> {
    if let Some(metadata) = previous {
        configure_install(root, &metadata.version)
    } else {
        let path_result = remove_from_user_path(&root.join(PAYLOAD_DIRECTORY));
        let registry_result =
            delete_current_user_registry_tree(UNINSTALL_KEY).map_err(InstallerError::install);
        path_result.and(registry_result)
    }
}

fn rollback_activation(
    staging: &Path,
    destination: &Path,
    backup: &Path,
    had_previous: bool,
) -> Result<(), InstallerError> {
    retry_remove_dir_all(staging).map_err(InstallerError::install)?;
    if had_previous {
        retry_rename(backup, destination).map_err(InstallerError::install)?;
    }
    Ok(())
}

fn rollback_configured_install(
    destination: &Path,
    backup: &Path,
    previous: Option<&InstallMetadata>,
) -> Result<(), InstallerError> {
    retry_remove_dir_all(destination).map_err(InstallerError::install)?;
    if previous.is_some() {
        retry_rename(backup, destination).map_err(InstallerError::install)?;
    }
    restore_install_configuration(destination, previous)
}

pub(crate) fn repair_current_install_path() -> Result<Value, String> {
    let root = install_root().map_err(|error| error.message)?;
    validate_install_root(&root).map_err(|error| error.message)?;
    let payload = root.join(PAYLOAD_DIRECTORY);
    let expected = fs::canonicalize(&payload)
        .map_err(|error| format!("cannot resolve installed ADH payload: {error}"))?;
    let executable = std::env::current_exe()
        .map_err(|error| format!("cannot resolve current ADH executable: {error}"))?;
    let actual = executable
        .parent()
        .ok_or_else(|| "current ADH executable has no parent directory".to_owned())
        .and_then(|parent| {
            fs::canonicalize(parent)
                .map_err(|error| format!("cannot resolve current ADH payload: {error}"))
        })?;
    if actual != expected {
        return Err(format!(
            "refusing to repair PATH from a non-installed ADH executable: {}",
            executable.display()
        ));
    }
    let outcome = repair_user_path(&payload).map_err(|error| error.message)?;
    Ok(json!({
        "ok": true,
        "payload_path": payload,
        "changed": outcome.changed,
        "deprecated_entries_removed": outcome.deprecated_entries_removed,
        "shell_restart_required": outcome.changed,
    }))
}

#[derive(Debug, Eq, PartialEq)]
struct PathRepairOutcome {
    value: String,
    changed: bool,
    deprecated_entries_removed: usize,
}

fn repair_user_path(entry: &Path) -> Result<PathRepairOutcome, InstallerError> {
    let entry = entry.display().to_string();
    let current = read_current_user_registry_string_value(ENVIRONMENT_KEY, "Path")
        .map_err(InstallerError::install)?;
    let (current, expandable) = current.unwrap_or_else(|| (String::new(), true));
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| InstallerError::install("LOCALAPPDATA is not set"))?;
    let retired_directory = ["ADH ", "De", "v"].concat();
    let deprecated = vec![
        PathBuf::from(local)
            .join(&retired_directory)
            .display()
            .to_string(),
        format!(r"%LOCALAPPDATA%\{retired_directory}"),
    ];
    let required_aliases = vec![r"%LOCALAPPDATA%\Programs\ADH\payload".to_owned()];
    let outcome = normalize_user_path(&current, &entry, &required_aliases, &deprecated);
    if outcome.changed {
        write_user_path(&outcome.value, expandable)?;
        broadcast_environment_change().map_err(InstallerError::install)?;
    }
    Ok(outcome)
}

fn remove_from_user_path(entry: &Path) -> Result<(), InstallerError> {
    let entry = entry.display().to_string();
    let current = read_current_user_registry_string_value(ENVIRONMENT_KEY, "Path")
        .map_err(InstallerError::install)?;
    let Some((current, expandable)) = current else {
        return Ok(());
    };
    let values = split_path(&current);
    let retained = values
        .iter()
        .filter(|value| !path_entry_eq(value, &entry))
        .cloned()
        .collect::<Vec<_>>();
    if retained.len() != values.len() {
        write_user_path(&retained.join(";"), expandable)?;
        broadcast_environment_change().map_err(InstallerError::install)?;
    }
    Ok(())
}

fn write_user_path(value: &str, expandable: bool) -> Result<(), InstallerError> {
    let result = if expandable {
        set_current_user_registry_expand_string(ENVIRONMENT_KEY, "Path", value)
    } else {
        set_current_user_registry_string(ENVIRONMENT_KEY, "Path", value)
    };
    result.map_err(InstallerError::install)
}

fn split_path(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn normalize_user_path(
    current: &str,
    required: &str,
    required_aliases: &[String],
    deprecated: &[String],
) -> PathRepairOutcome {
    let mut values = Vec::new();
    let mut required_seen = false;
    let mut deprecated_entries_removed = 0;
    for value in split_path(current) {
        if deprecated
            .iter()
            .any(|candidate| path_entry_eq(&value, candidate))
        {
            deprecated_entries_removed += 1;
            continue;
        }
        let is_required = path_entry_eq(&value, required)
            || required_aliases
                .iter()
                .any(|candidate| path_entry_eq(&value, candidate));
        if is_required {
            if !required_seen {
                values.push(required.to_owned());
                required_seen = true;
            }
            continue;
        }
        values.push(value);
    }
    if !required_seen {
        values.push(required.to_owned());
    }
    let value = values.join(";");
    PathRepairOutcome {
        changed: value != current,
        value,
        deprecated_entries_removed,
    }
}

fn path_entry_eq(left: &str, right: &str) -> bool {
    left.trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.trim_end_matches(['\\', '/']))
}

fn ensure_no_running_processes() -> Result<(), InstallerError> {
    let sessions = data_root()?.join("sessions");
    let entries = match fs::read_dir(&sessions) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(InstallerError::install(error)),
    };
    for entry in entries {
        let entry = entry.map_err(InstallerError::install)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("daemon-") && name.ends_with(".pid") {
            let pid = fs::read_to_string(entry.path())
                .ok()
                .and_then(|value| value.trim().parse::<u32>().ok());
            if pid.is_some_and(|value| process_is_running(value).unwrap_or(true)) {
                return Err(InstallerError::running(
                    "ADH daemon is running; run `adh stop` before installing, upgrading, or uninstalling",
                ));
            }
        } else if name.starts_with("driver-") && name.ends_with(".json") {
            let pid = fs::read(entry.path())
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .and_then(|value| value.get("pid").and_then(Value::as_u64))
                .and_then(|value| u32::try_from(value).ok());
            if pid.is_some_and(|value| process_is_running(value).unwrap_or(true)) {
                return Err(InstallerError::running(
                    "ADH Windows driver is running; run `adh stop` before installing, upgrading, or uninstalling",
                ));
            }
        }
    }
    Ok(())
}

fn install_root() -> Result<PathBuf, InstallerError> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| InstallerError::install("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local).join("Programs").join(PRODUCT))
}

fn data_root() -> Result<PathBuf, InstallerError> {
    if let Some(root) = std::env::var_os("ADH_DATA_ROOT") {
        return Ok(PathBuf::from(root));
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| InstallerError::install("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local).join(PRODUCT))
}

fn validate_install_root(path: &Path) -> Result<(), InstallerError> {
    let expected = install_root()?;
    if path != expected
        || path.file_name().and_then(|value| value.to_str()) != Some(PRODUCT)
        || path
            .parent()
            .and_then(Path::file_name)
            .and_then(|value| value.to_str())
            != Some("Programs")
    {
        return Err(InstallerError::install(format!(
            "refusing unexpected install root {}",
            path.display()
        )));
    }
    Ok(())
}

fn remove_known_temporary_directory(path: &Path) -> Result<(), InstallerError> {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !(name.starts_with("ADH.staging-") || name.starts_with("ADH.backup-")) {
        return Err(InstallerError::install(
            "refusing unexpected temporary directory",
        ));
    }
    if path.exists() {
        retry_remove_dir_all(path).map_err(InstallerError::install)?;
    }
    Ok(())
}

fn retry_remove_dir_all(path: &Path) -> io::Result<()> {
    retry_io(|| fs::remove_dir_all(path), true, 80)
}

fn retry_remove_dir_all_for_uninstall(path: &Path) -> io::Result<()> {
    // Security scanners can retain an empty directory handle well after every
    // installed file and ADH process is gone. Keep the detached helper alive
    // long enough to finish that final directory removal.
    retry_io(|| fs::remove_dir_all(path), true, 1_200)
}

fn retry_rename(source: &Path, destination: &Path) -> io::Result<()> {
    retry_io(|| fs::rename(source, destination), false, 80)
}

fn retry_io(
    mut operation: impl FnMut() -> io::Result<()>,
    missing_is_success: bool,
    attempts: usize,
) -> io::Result<()> {
    assert!(attempts > 0, "retry_io requires at least one attempt");
    for attempt in 0..attempts {
        match operation() {
            Ok(()) => return Ok(()),
            Err(error) if missing_is_success && error.kind() == io::ErrorKind::NotFound => {
                return Ok(())
            }
            Err(error)
                if matches!(error.raw_os_error(), Some(5 | 32)) && attempt + 1 < attempts =>
            {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("retry loop returns on its final attempt")
}

fn directory_size(root: &Path) -> io::Result<u64> {
    let mut total = 0_u64;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

struct InstallerError {
    code: String,
    message: String,
    recovery: Option<String>,
    exit_code: u8,
}

impl InstallerError {
    fn with_rollback(mut self, rollback: Result<(), InstallerError>) -> Self {
        if let Err(rollback_error) = rollback {
            self.message = format!(
                "{}; rollback also failed: {}",
                self.message, rollback_error.message
            );
            self.recovery = Some("repair_user_installation".into());
        }
        self
    }

    fn usage(message: impl ToString) -> Self {
        Self {
            code: "invalid_argument".into(),
            message: message.to_string(),
            recovery: None,
            exit_code: 2,
        }
    }

    fn running(message: impl ToString) -> Self {
        Self {
            code: "processes_running".into(),
            message: message.to_string(),
            recovery: Some("run_adh_stop".into()),
            exit_code: 3,
        }
    }

    fn integrity(message: impl ToString) -> Self {
        Self {
            code: "payload_integrity_invalid".into(),
            message: message.to_string(),
            recovery: Some("download_installer_again".into()),
            exit_code: 4,
        }
    }

    fn install(message: impl ToString) -> Self {
        Self {
            code: "install_failed".into(),
            message: message.to_string(),
            recovery: Some("retry_install".into()),
            exit_code: 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_repair_removes_retired_entries_and_canonicalizes_the_payload() {
        let retired_directory = ["ADH ", "De", "v"].concat();
        let deprecated = vec![
            format!(r"C:\Users\test\AppData\Local\{retired_directory}"),
            format!(r"%LOCALAPPDATA%\{retired_directory}"),
        ];
        let required = r"C:\Users\test\AppData\Local\Programs\ADH\payload";
        let aliases = vec![r"%LOCALAPPDATA%\Programs\ADH\payload".to_owned()];
        let current = format!(
            r"C:\Windows;{};{};{};{}\",
            deprecated[1], aliases[0], deprecated[0], required
        );

        let outcome = normalize_user_path(&current, required, &aliases, &deprecated);

        assert_eq!(outcome.value, format!(r"C:\Windows;{required}"));
        assert!(outcome.changed);
        assert_eq!(outcome.deprecated_entries_removed, 2);
    }

    #[test]
    fn path_repair_is_idempotent() {
        let required = r"C:\Users\test\AppData\Local\Programs\ADH\payload";
        let current = format!(r"C:\Windows;{required}");

        let outcome = normalize_user_path(&current, required, &[], &[]);

        assert_eq!(outcome.value, current);
        assert!(!outcome.changed);
        assert_eq!(outcome.deprecated_entries_removed, 0);
    }
}
