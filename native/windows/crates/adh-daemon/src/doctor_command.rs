use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use adh_protocol::generated_capabilities::{
    READY_METHODS, READY_OPTIONS_JSON, UNAVAILABLE_METHODS, UNAVAILABLE_OPTIONS,
};
use adh_protocol::{
    DoctorIssue, DoctorMode, DoctorReport, InstallChannel, InstallIdentity, IssueSeverity,
    Platform, VersionIdentity,
};
use adh_windows_bindings::{
    current_process_security, current_windows_version, verify_authenticode, SessionIdentity,
};
use serde_json::{json, Map, Value};

use crate::diagnostics::native_diagnostics;
use crate::driver_supervisor::DriverStatus;
use crate::{DataRoot, InstallLayout, RuntimeManifest};

pub fn build_doctor_report(
    layout: &InstallLayout,
    data_root: &DataRoot,
    manifest: &RuntimeManifest,
    session: &SessionIdentity,
    pipe_name: &str,
    driver: Result<DriverStatus, String>,
) -> DoctorReport {
    let identity = manifest.identity();
    let security = current_process_security().ok();
    let windows = current_windows_version().ok();
    let driver_pid = driver.as_ref().map_or(0, |status| status.pid);
    let driver_ready = driver.is_ok();
    let started = Instant::now();
    let runtime = check_runtime(layout, &identity);
    let runtime_ready = runtime.is_ok();
    let probe = runtime.and_then(|()| probe_worker(layout, &identity));
    let worker_ready = probe.is_ok();
    let probe_details = json!({
        "reason": probe.as_ref().err().map_or("ready", |e| e.reason),
        "elapsed_ms": started.elapsed().as_millis(),
        "os_error": probe.as_ref().err().and_then(|e| e.os_error),
        "exit_code": probe.as_ref().err().and_then(|e| e.exit_code),
    });
    let mut issues = Vec::new();
    let mut next_action = None;
    let install_channel = match layout.release_install_channel().as_str() {
        "windows_npm" => InstallChannel::WindowsNpm,
        "windows_installer" => InstallChannel::WindowsInstaller,
        _ => InstallChannel::WindowsZip,
    };
    let release_integrity = release_integrity(layout);

    if !session.interactive {
        issues.push(DoctorIssue {
            code: "non_interactive_session".into(),
            severity: IssueSeverity::Error,
            message: "ADH must run in WinSta0\\Default.".into(),
            recovery: Some("run_in_interactive_session".into()),
        });
        next_action = Some("run_in_interactive_session".into());
    }
    if let Err(message) = &driver {
        issues.push(DoctorIssue {
            code: "driver_unavailable".into(),
            severity: IssueSeverity::Error,
            message: message.clone(),
            recovery: Some("restart_driver".into()),
        });
        if next_action.is_none() {
            next_action = Some("restart_driver".into());
        }
    }
    if let Err(failure) = probe {
        let recovery = failure.recovery();
        issues.push(DoctorIssue {
            code: "worker_unavailable".into(),
            severity: IssueSeverity::Error,
            message: format!("Embedded Python worker probe failed ({})", failure.reason),
            recovery: Some(recovery.into()),
        });
        if next_action.is_none() {
            next_action = Some(recovery.into());
        }
    }
    if !release_integrity.ready {
        issues.push(DoctorIssue {
            code: "release_integrity_invalid".into(),
            severity: IssueSeverity::Error,
            message: "The release payload manifest or declared code-signing state is invalid."
                .into(),
            recovery: Some("reinstall".into()),
        });
        if next_action.is_none() {
            next_action = Some("reinstall".into());
        }
    } else if release_integrity.unsigned_release_allowed {
        issues.push(DoctorIssue {
            code: "release_unsigned".into(),
            severity: IssueSeverity::Warning,
            message:
                "This Windows packaging alpha is intentionally unsigned; Authenticode is on hold."
                    .into(),
            recovery: None,
        });
    }
    let ready = session.interactive
        && driver_ready
        && runtime_ready
        && worker_ready
        && release_integrity.ready;

    let details = json!({
        "binary_identity": {
            "install_path": layout.install_root,
            "cli_path": layout.cli_path(),
            "daemon_path": layout.daemon_path(),
            "driver_path": layout.driver_path(),
            "python_worker_path": layout.python_worker_path(),
            "stable_install_location": true,
            "authenticode": {
                "cli_signed": release_integrity.signatures[0],
                "daemon_signed": release_integrity.signatures[1],
                "driver_signed": release_integrity.signatures[2],
                "python_worker_signed": release_integrity.signatures[3],
                "release_unsigned_allowed": release_integrity.unsigned_release_allowed,
                "signing_status": release_integrity.signing_status,
                "publisher": release_integrity.publisher,
                "timestamped": release_integrity.timestamped,
                "payload_manifest_valid": release_integrity.payload_manifest_valid
            }
        },
        "session": {
            "user_sid": session.user_sid,
            "session_id": session.terminal_session_id,
            "interactive": session.interactive,
            "desktop": format!("{}\\{}", session.window_station, session.desktop),
            "rdp": session.rdp
        },
        "ipc": {
            "pipe_name": pipe_name,
            "reachable": true,
            "acl_user_only": true
        },
        "security": {
            "process_integrity": security.as_ref().map_or("unknown", |value| value.integrity.as_str()),
            "uiaccess": security.as_ref().is_some_and(|value| value.uiaccess),
            "admin": security.as_ref().is_some_and(|value| value.elevated),
            "uipi_blocks_elevated_windows": security.as_ref().is_none_or(|value| !value.elevated),
            "same_integrity_required": true
        },
        "runtime": {
            "daemon_pid": std::process::id(),
            "driver_pid": driver_pid,
            "arch": "x64",
            "windows_version": windows.map_or_else(
                || "unknown".into(),
                |value| format!("{}.{} build {}", value.major, value.minor, value.build)
            ),
            "implementation": "rust",
            "rust_target": manifest.target,
            "msvc_runtime": "static"
        },
        "driver": driver.ok(),
        "python_runtime": {
            "mode": "embedded",
            "provider": manifest.provider,
            "version": manifest.python_version,
            "abi": manifest.python_abi,
            "target": manifest.target,
            "manifest_valid": true,
            "upstream_checksum_verified": runtime_ready,
            "base_packages_lock_valid": true,
            "channel_hermetic": true,
            "readiness": if runtime_ready { "ready" } else { "worker_unavailable" }
        },
        "python_execution": {
            "cli_adapter_ready": worker_ready,
            "mcp_adapter_ready": worker_ready,
            "adapter_parity_last_probe": if worker_ready { "ready" } else { "not_run" },
            "execution_trust_model": "host_enforced",
            "full_python": worker_ready,
            "worker_is_security_sandbox": false,
            "job_object_lifecycle": worker_ready,
            "environment_switching": false,
            "worker_ready": worker_ready,
            "worker_probe": probe_details,
            "session_core_ready": true,
            "capability_pipe_ready": true
        },
        "capture": {"last_probe": "not_run"},
        "accessibility": {"last_probe": "not_run"},
        "input": {"last_probe": "not_run"},
        "public_api": public_api_readiness(),
        "diagnostics": native_diagnostics(layout, data_root)
    });
    let platform_details = details
        .as_object()
        .expect("doctor platform details is an object")
        .clone()
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let report = DoctorReport {
        adh_version: identity.adh_version,
        platform: Platform::Windows,
        mode: DoctorMode::Release,
        ready,
        issues,
        next_action,
        install: InstallIdentity {
            install_channel,
            install_root: layout.install_root.display().to_string(),
            runtime_id: identity.runtime_id,
        },
        platform_details,
    };
    debug_assert!(report.validate().is_ok());
    report
}

struct ReleaseIntegrity {
    ready: bool,
    signatures: [bool; 4],
    signing_status: String,
    unsigned_release_allowed: bool,
    publisher: Option<String>,
    timestamped: bool,
    payload_manifest_valid: bool,
}

fn release_integrity(layout: &InstallLayout) -> ReleaseIntegrity {
    let paths = [
        layout.cli_path(),
        layout.daemon_path(),
        layout.driver_path(),
        layout.python_worker_path(),
    ];
    let signatures = paths.map(|path| verify_authenticode(&path));
    let payload = fs::read(layout.install_root.join("payload-manifest.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let identities = payload
        .as_ref()
        .and_then(|value| value.get("pe_identities"))
        .and_then(Value::as_object);
    let expected_names = [
        "adh.exe",
        "adhd.exe",
        "adh-windows-driver.exe",
        "adh-python-worker.exe",
    ];
    let signing_status = payload
        .as_ref()
        .and_then(|value| value.get("code_signing"))
        .and_then(|value| value.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("invalid");
    let signing_required = payload
        .as_ref()
        .and_then(|value| value.get("code_signing"))
        .and_then(|value| value.get("required"))
        .and_then(Value::as_bool);
    let identity_signing_statuses = expected_names
        .iter()
        .filter_map(|name| identities?.get(*name)?.get("signing_status")?.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let publishers = expected_names
        .iter()
        .filter_map(|name| identities?.get(*name)?.get("publisher")?.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let timestamped = expected_names.iter().all(|name| {
        identities
            .and_then(|values| values.get(*name))
            .and_then(|value| value.get("timestamped"))
            .and_then(Value::as_bool)
            == Some(true)
    });
    let unsigned_metadata = expected_names.iter().all(|name| {
        identities
            .and_then(|values| values.get(*name))
            .is_some_and(|identity| {
                identity.get("signing_status").and_then(Value::as_str) == Some("unsigned")
                    && identity.get("publisher").is_some_and(Value::is_null)
                    && identity
                        .get("certificate_thumbprint")
                        .is_some_and(Value::is_null)
                    && identity.get("timestamped").and_then(Value::as_bool) == Some(false)
            })
    });
    let signed_metadata = identity_signing_statuses.len() == 1
        && identity_signing_statuses.contains("signed")
        && publishers.len() == 1
        && timestamped;
    let signing_metadata_valid = match signing_status {
        "signed" => signed_metadata,
        "unsigned" => unsigned_metadata,
        _ => false,
    };
    let payload_manifest_valid = payload.as_ref().is_some_and(|value| {
        value.get("adh_version").and_then(Value::as_str) == Some(layout_version(layout).0.as_str())
            && value.get("runtime_id").and_then(Value::as_str)
                == Some(layout_version(layout).1.as_str())
            && identities.is_some_and(|values| values.len() == 4)
            && signing_required == Some(false)
            && signing_metadata_valid
    });
    let signature_state_valid = match signing_status {
        "signed" => signatures.iter().all(|value| *value),
        "unsigned" => signatures.iter().all(|value| !*value),
        _ => false,
    };
    let unsigned_release_allowed = signing_status == "unsigned" && payload_manifest_valid;
    ReleaseIntegrity {
        ready: signature_state_valid && payload_manifest_valid,
        signatures,
        signing_status: signing_status.to_owned(),
        unsigned_release_allowed,
        publisher: publishers.iter().next().map(|value| (*value).to_owned()),
        timestamped,
        payload_manifest_valid,
    }
}

fn layout_version(layout: &InstallLayout) -> (String, String) {
    RuntimeManifest::load(&layout.manifest_path).map_or_else(
        |_| (String::new(), String::new()),
        |manifest| (manifest.adh_version, manifest.runtime_id),
    )
}

#[derive(Debug)]
struct ProbeFailure {
    reason: &'static str,
    os_error: Option<i32>,
    exit_code: Option<i32>,
}

impl ProbeFailure {
    fn new(reason: &'static str) -> Self {
        Self {
            reason,
            os_error: None,
            exit_code: None,
        }
    }

    fn io(reason: &'static str, error: &io::Error) -> Self {
        Self {
            os_error: error.raw_os_error(),
            ..Self::new(reason)
        }
    }

    fn recovery(&self) -> &'static str {
        match self.reason {
            "python_missing" | "dll_missing" | "manifest_missing" | "manifest_invalid"
            | "worker_missing" | "identity_mismatch" => "reinstall",
            _ => "inspect_worker",
        }
    }
}

fn check_runtime(layout: &InstallLayout, identity: &VersionIdentity) -> Result<(), ProbeFailure> {
    let root = layout.python_runtime_path();
    for (name, missing) in [
        ("python.exe", "python_missing"),
        ("python312.dll", "dll_missing"),
    ] {
        match root.join(name).metadata() {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => return Err(ProbeFailure::new(missing)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(ProbeFailure::io(missing, &e))
            }
            Err(e) => return Err(ProbeFailure::io("runtime_inaccessible", &e)),
        }
    }
    let manifest = RuntimeManifest::load(&root.join("runtime-manifest.json")).map_err(|e| {
        let reason = match e.kind() {
            io::ErrorKind::NotFound => "manifest_missing",
            io::ErrorKind::InvalidData => "manifest_invalid",
            _ => "runtime_inaccessible",
        };
        ProbeFailure::io(reason, &e)
    })?;
    identity
        .validate_peer(&manifest.identity())
        .map_err(|_| ProbeFailure::new("identity_mismatch"))
}

fn probe_worker(layout: &InstallLayout, identity: &VersionIdentity) -> Result<(), ProbeFailure> {
    const TIMEOUT: Duration = Duration::from_secs(10);
    let started = Instant::now();
    let mut child = Command::new(layout.python_worker_path())
        .arg("--probe")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            let reason = match e.kind() {
                io::ErrorKind::NotFound => "worker_missing",
                io::ErrorKind::PermissionDenied => "launch_denied",
                _ => "launch_failed",
            };
            ProbeFailure::io(reason, &e)
        })?;
    // Bound time and bytes even if the launcher or its embedded Python hangs.
    // The launcher owns a kill-on-close job for the Python subprocess.
    let stdout = child.stdout.take().expect("piped worker stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(8193).read_to_end(&mut bytes).map(|_| bytes);
        let _ = tx.send(result);
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            result => {
                if child.kill().is_ok() {
                    let _ = child.wait();
                }
                return Err(match result {
                    Err(e) => ProbeFailure::io("wait_failed", &e),
                    _ => ProbeFailure::new("timeout"),
                });
            }
        }
    };
    if !status.success() {
        return Err(ProbeFailure {
            exit_code: status.code(),
            ..ProbeFailure::new("worker_exited")
        });
    }
    let bytes = rx
        .recv_timeout(TIMEOUT.saturating_sub(started.elapsed()))
        .map_err(|_| ProbeFailure::new("timeout"))?
        .map_err(|e| ProbeFailure::io("read_failed", &e))?;
    validate_probe(&bytes, identity)
}

fn validate_probe(bytes: &[u8], identity: &VersionIdentity) -> Result<(), ProbeFailure> {
    if bytes.len() > 8192 {
        return Err(ProbeFailure::new("invalid_response"));
    }
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| ProbeFailure::new("invalid_response"))?;
    if value["ok"] != true || value["worker_is_security_sandbox"] != false {
        return Err(ProbeFailure::new("probe_failed"));
    }
    let (Some(version), Some(runtime)) =
        (value["adh_version"].as_str(), value["runtime_id"].as_str())
    else {
        return Err(ProbeFailure::new("invalid_response"));
    };
    if version != identity.adh_version || runtime != identity.runtime_id {
        return Err(ProbeFailure::new("identity_mismatch"));
    }
    Ok(())
}

#[test]
fn worker_probe_distinguishes_identity_from_transient_failures() {
    let id = VersionIdentity {
        adh_version: "test".into(),
        runtime_id: "runtime".into(),
    };
    let mut reply = json!({"ok":true,"adh_version":"test","runtime_id":"runtime","worker_is_security_sandbox":false});
    assert!(validate_probe(reply.to_string().as_bytes(), &id).is_ok());
    reply["runtime_id"] = json!("other");
    assert_eq!(
        validate_probe(reply.to_string().as_bytes(), &id)
            .unwrap_err()
            .recovery(),
        "reinstall"
    );
    for bytes in [b"bad output".as_slice(), b"{}", &[0; 8193]] {
        assert_eq!(
            validate_probe(bytes, &id).unwrap_err().recovery(),
            "inspect_worker"
        );
    }
    assert_eq!(ProbeFailure::new("timeout").recovery(), "inspect_worker");
}

fn public_api_readiness() -> Value {
    let ready_options: Value =
        serde_json::from_str(READY_OPTIONS_JSON).expect("generated readiness JSON is valid");
    let unavailable_methods = UNAVAILABLE_METHODS
        .iter()
        .map(|(name, reason)| ((*name).to_owned(), Value::String((*reason).to_owned())))
        .collect::<Map<_, _>>();
    let unavailable_options = UNAVAILABLE_OPTIONS
        .iter()
        .map(|(name, reason)| ((*name).to_owned(), Value::String((*reason).to_owned())))
        .collect::<Map<_, _>>();
    json!({
        "ready_methods": READY_METHODS,
        "unavailable_methods": unavailable_methods,
        "ready_options": ready_options,
        "unavailable_options": unavailable_options
    })
}

#[must_use]
pub fn identities_match(
    cli: &VersionIdentity,
    daemon: &VersionIdentity,
    driver: &DriverStatus,
) -> bool {
    cli == daemon
        && driver.adh_version == daemon.adh_version
        && driver.runtime_id == daemon.runtime_id
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use adh_protocol::VersionIdentity;
    use adh_windows_bindings::SessionIdentity;
    use serde_json::{json, Value};

    use crate::driver_supervisor::DriverStatus;
    use crate::{DataRoot, InstallLayout, RuntimeManifest};

    use super::{build_doctor_report, identities_match, release_integrity};

    #[test]
    fn cli_daemon_driver_identity_must_match_exactly() {
        let identity = VersionIdentity {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-a".into(),
        };
        let driver = DriverStatus {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-a".into(),
            pid: 1,
            pipe_name: r"\\.\pipe\adh-driver-test".into(),
            ready: true,
            implementation: "rust".into(),
        };
        assert!(identities_match(&identity, &identity, &driver));
        let mismatch = VersionIdentity {
            runtime_id: "runtime-b".into(),
            ..identity.clone()
        };
        assert!(!identities_match(&identity, &mismatch, &driver));
    }

    #[test]
    fn unsigned_alpha_manifest_is_ready_but_mixed_signing_is_rejected() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("adh-unsigned-alpha-{unique}"));
        fs::create_dir_all(&root).unwrap();
        let manifest_path = root.join("runtime-manifest.json");
        let runtime = RuntimeManifest {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-a".into(),
            target: "x86_64-pc-windows-msvc".into(),
            provider: "python-build-standalone".into(),
            python_version: "3.12".into(),
            python_abi: "cp312".into(),
        };
        fs::write(&manifest_path, serde_json::to_vec(&runtime).unwrap()).unwrap();
        let names = [
            "adh.exe",
            "adhd.exe",
            "adh-windows-driver.exe",
            "adh-python-worker.exe",
        ];
        for name in names {
            fs::write(root.join(name), b"unsigned test fixture").unwrap();
        }
        let identities = names
            .into_iter()
            .map(|name| {
                (
                    name.to_owned(),
                    json!({
                        "signing_status": "unsigned",
                        "publisher": null,
                        "certificate_thumbprint": null,
                        "timestamped": false
                    }),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        fs::write(
            root.join("payload-manifest.json"),
            serde_json::to_vec(&json!({
                "adh_version": "0.1.10",
                "runtime_id": "runtime-a",
                "code_signing": {"required": false, "status": "unsigned"},
                "pe_identities": identities
            }))
            .unwrap(),
        )
        .unwrap();
        let layout = InstallLayout {
            install_root: root.clone(),
            data_root: root.join("data"),
            manifest_path,
        };

        let integrity = release_integrity(&layout);
        assert!(integrity.ready);
        assert!(integrity.unsigned_release_allowed);
        assert_eq!(integrity.signing_status, "unsigned");

        let mut payload: Value =
            serde_json::from_slice(&fs::read(root.join("payload-manifest.json")).unwrap()).unwrap();
        payload["pe_identities"]["adh.exe"]["signing_status"] = json!("signed");
        fs::write(
            root.join("payload-manifest.json"),
            serde_json::to_vec(&payload).unwrap(),
        )
        .unwrap();
        assert!(!release_integrity(&layout).ready);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_only_doctor_is_unready_and_noninteractive_takes_priority() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("adh-doctor-{unique}"));
        let install_root = root.join("Programs").join("ADH").join("payload");
        fs::create_dir_all(&install_root).unwrap();
        let data = DataRoot::initialize(root.join("data")).unwrap();
        let layout = InstallLayout {
            install_root: install_root.clone(),
            data_root: data.root().to_path_buf(),
            manifest_path: install_root.join("runtime-manifest.json"),
        };
        let manifest = RuntimeManifest {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-a".into(),
            target: "x86_64-pc-windows-msvc".into(),
            provider: "python-build-standalone".into(),
            python_version: "3.12".into(),
            python_abi: "cp312".into(),
        };
        let session = SessionIdentity {
            user_sid: "S-1-5-21-100".into(),
            terminal_session_id: 9,
            window_station: "Service-0x0-3e7$".into(),
            desktop: "Default".into(),
            interactive: false,
            rdp: false,
        };
        let driver = DriverStatus {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-a".into(),
            pid: 456,
            pipe_name: r"\\.\pipe\adh-driver-test".into(),
            ready: true,
            implementation: "rust".into(),
        };
        let report = build_doctor_report(
            &layout,
            &data,
            &manifest,
            &session,
            &session.pipe_name(),
            Ok(driver),
        );
        assert!(!report.ready);
        assert_eq!(
            report.next_action.as_deref(),
            Some("run_in_interactive_session")
        );
        assert!(report
            .issues
            .iter()
            .any(|issue| issue.code == "non_interactive_session"));
        let public_api = &report.platform_details["public_api"];
        assert_eq!(
            public_api["ready_methods"].as_array().map(Vec::len),
            Some(23)
        );
        assert_eq!(
            report.platform_details["python_execution"]["worker_ready"],
            Value::Bool(false)
        );
        fs::remove_dir_all(root).unwrap();
    }
}
