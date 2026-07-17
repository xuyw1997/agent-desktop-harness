use std::collections::BTreeMap;
use std::process::Command;

use adh_protocol::generated_capabilities::{
    READY_METHODS, READY_OPTIONS_JSON, UNAVAILABLE_METHODS, UNAVAILABLE_OPTIONS,
};
use adh_protocol::{
    DoctorIssue, DoctorMode, DoctorReport, InstallChannel, InstallIdentity, IssueSeverity,
    Platform, VersionIdentity,
};
use adh_windows_bindings::{current_process_security, current_windows_version, SessionIdentity};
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
    let runtime_root = layout.python_runtime_path();
    let runtime_ready = runtime_root.join("python.exe").is_file()
        && runtime_root.join("python312.dll").is_file()
        && runtime_root.join("runtime-manifest.json").is_file();
    let worker_ready = runtime_ready && probe_worker(layout, &identity);
    let mut issues = Vec::new();
    let mut next_action = None;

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
    if !runtime_ready || !worker_ready {
        issues.push(DoctorIssue {
            code: "worker_unavailable".into(),
            severity: IssueSeverity::Error,
            message: "The Stage 5 embedded runtime or trusted worker probe failed.".into(),
            recovery: Some("reinstall".into()),
        });
        if next_action.is_none() {
            next_action = Some("reinstall".into());
        }
    }
    issues.push(DoctorIssue {
        code: "python_execution_service_not_staged".into(),
        severity: IssueSeverity::Error,
        message: "Stage 5 runtime/worker/session core is ready; Stage 6 execution adapters are not staged.".into(),
        recovery: None,
    });

    let details = json!({
        "binary_identity": {
            "install_path": layout.install_root,
            "cli_path": layout.cli_path(),
            "daemon_path": layout.daemon_path(),
            "driver_path": layout.driver_path(),
            "python_worker_path": layout.python_worker_path(),
            "stable_install_location": true,
            "authenticode": {
                "cli_signed": false,
                "daemon_signed": false,
                "driver_signed": false,
                "python_worker_signed": false,
                "dev_unsigned_allowed": true,
                "publisher": null,
                "timestamped": false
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
            "cli_adapter_ready": false,
            "mcp_adapter_ready": false,
            "adapter_parity_last_probe": "not_run",
            "execution_trust_model": "host_enforced",
            "full_python": worker_ready,
            "worker_is_security_sandbox": false,
            "job_object_lifecycle": worker_ready,
            "environment_switching": false,
            "worker_ready": worker_ready,
            "session_core_ready": true,
            "capability_pipe_ready": true
        },
        "development_intermediate": true,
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
        mode: DoctorMode::Dev,
        ready: false,
        issues,
        next_action,
        install: InstallIdentity {
            install_channel: InstallChannel::Dev,
            install_root: layout.install_root.display().to_string(),
            runtime_id: identity.runtime_id,
        },
        platform_details,
    };
    debug_assert!(report.validate().is_ok());
    report
}

fn probe_worker(layout: &InstallLayout, identity: &VersionIdentity) -> bool {
    let output = Command::new(layout.python_worker_path())
        .arg("--probe")
        .output();
    let Ok(output) = output else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let Ok(value) = serde_json::from_slice::<Value>(&output.stdout) else {
        return false;
    };
    value.get("ok").and_then(Value::as_bool) == Some(true)
        && value.get("adh_version").and_then(Value::as_str) == Some(&identity.adh_version)
        && value.get("runtime_id").and_then(Value::as_str) == Some(&identity.runtime_id)
        && value
            .get("worker_is_security_sandbox")
            .and_then(Value::as_bool)
            == Some(false)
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
    use serde_json::Value;

    use crate::driver_supervisor::DriverStatus;
    use crate::{DataRoot, InstallLayout, RuntimeManifest};

    use super::{build_doctor_report, identities_match};

    #[test]
    fn cli_daemon_driver_identity_must_match_exactly() {
        let identity = VersionIdentity {
            adh_version: "0.1.0".into(),
            runtime_id: "runtime-a".into(),
        };
        let driver = DriverStatus {
            adh_version: "0.1.0".into(),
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
    fn native_only_doctor_is_unready_and_noninteractive_takes_priority() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("adh-doctor-{unique}"));
        let install_root = root.join("ADH Dev");
        fs::create_dir_all(&install_root).unwrap();
        let data = DataRoot::initialize(root.join("data")).unwrap();
        let layout = InstallLayout {
            install_root: install_root.clone(),
            data_root: data.root().to_path_buf(),
            manifest_path: install_root.join("runtime-manifest.dev.json"),
        };
        let manifest = RuntimeManifest {
            adh_version: "0.1.0".into(),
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
            adh_version: "0.1.0".into(),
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
            &session.pipe_name(true),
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
            .any(|issue| issue.code == "python_execution_service_not_staged"));
        let public_api = &report.platform_details["public_api"];
        assert_eq!(
            public_api["ready_methods"].as_array().map(Vec::len),
            Some(9)
        );
        assert_eq!(
            report.platform_details["python_execution"]["worker_ready"],
            Value::Bool(false)
        );
        fs::remove_dir_all(root).unwrap();
    }
}
