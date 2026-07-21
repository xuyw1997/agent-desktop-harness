use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use adh_daemon::RuntimeManifest;
use adh_windows_bindings::ProcessJob;
use serde_json::json;

const BOOTSTRAP: &str = "import os,runpy,sys;sys.path.insert(0,os.path.join(os.path.dirname(sys.executable),'base-packages'));runpy.run_module('adh.python_runtime.worker',run_name='__main__')";
const PROBE: &str = "import json,os,sys;sys.path.insert(0,os.path.join(os.path.dirname(sys.executable),'base-packages'));from adh.python_runtime.worker import TrustedWorker;from adh.sdk.models import CellRequest;m=json.load(open(os.path.join(os.path.dirname(sys.executable),'runtime-manifest.json'),encoding='utf-8'));r=TrustedWorker(adh_version=m['adh_version'],runtime_id=m['runtime_id'],session_id='probe',generation=1).execute(CellRequest('emit(6*7)'));print(json.dumps({'ok':r['status']=='ok' and r['emitted']==[{'type':'json','value':42}],'adh_version':m['adh_version'],'runtime_id':m['runtime_id'],'python_version':sys.version.split()[0],'trusted_cell_emitted':r['emitted'],'worker_is_security_sandbox':False}))";

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("adh-python-worker: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<u8> {
    let executable = std::fs::canonicalize(env::current_exe()?)?;
    let install_root = executable
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "launcher has no parent"))?;
    let runtime = install_root.join("python-runtime");
    let python = runtime.join("python.exe");
    let manifest_path = runtime.join("runtime-manifest.json");
    validate_runtime(&python, &runtime.join("python312.dll"), &manifest_path)?;
    let manifest = RuntimeManifest::load(&manifest_path)?;
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--identity")) {
        println!(
            "{}",
            json!({"adh_version": manifest.adh_version, "runtime_id": manifest.runtime_id})
        );
        return Ok(0);
    }
    let probe = env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--probe"));
    if !probe {
        for name in [
            "ADH_CONTROL_PIPE",
            "ADH_DAEMON_PIPE",
            "ADH_WORKER_SESSION_ID",
            "ADH_WORKER_GENERATION",
        ] {
            if env::var_os(name).is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("daemon did not provide {name}"),
                ));
            }
        }
    }
    let mut command = fixed_command(&python, &runtime, if probe { PROBE } else { BOOTSTRAP });
    let mut child = command.spawn()?;
    let job = ProcessJob::kill_on_close()?;
    job.assign(&child)?;
    let status = child.wait()?;
    Ok(status.code().unwrap_or(1).clamp(0, 255) as u8)
}

fn validate_runtime(python: &Path, dll: &Path, manifest: &Path) -> io::Result<()> {
    for path in [python, dll, manifest] {
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("incomplete sibling runtime: {}", path.display()),
            ));
        }
    }
    Ok(())
}

fn fixed_command(python: &Path, runtime: &Path, bootstrap: &str) -> Command {
    let mut command = Command::new(python);
    command
        .arg("-I")
        .arg("-c")
        .arg(bootstrap)
        .current_dir(runtime)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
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
    command
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONSAFEPATH", "1");
    command
}

#[allow(dead_code)]
fn sibling_runtime(executable: &Path) -> io::Result<PathBuf> {
    executable
        .parent()
        .map(|path| path.join("python-runtime"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "launcher has no parent"))
}
