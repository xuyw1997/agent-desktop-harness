use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use adh_windows_bindings::{install_crash_handler, process_is_running};
use serde::Serialize;

#[derive(Serialize)]
struct DriverStatus<'a> {
    adh_version: &'a str,
    runtime_id: &'a str,
    pid: u32,
    ready: bool,
    implementation: &'static str,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("adh-windows-driver: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let command = arguments.next().unwrap_or_else(|| "help".into());
    let options = parse_options(arguments)?;
    if command != "serve" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected the serve command",
        ));
    }
    let data_root = required_path(&options, "--data-root")?;
    install_crash_handler("adh-windows-driver", &data_root.join("crash"));
    let status_path = required_path(&options, "--status-file")?;
    let adh_version = required(&options, "--adh-version")?;
    let runtime_id = required(&options, "--runtime-id")?;
    let parent_pid = required(&options, "--parent-pid")?
        .parse::<u32>()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    write_status(
        &status_path,
        &DriverStatus {
            adh_version,
            runtime_id,
            pid: std::process::id(),
            ready: true,
            implementation: "rust",
        },
    )?;
    loop {
        thread::sleep(Duration::from_millis(250));
        if !process_is_running(parent_pid)? {
            let _ = fs::remove_file(&status_path);
            return Ok(());
        }
    }
}

fn parse_options(arguments: impl Iterator<Item = String>) -> io::Result<HashMap<String, String>> {
    let mut options = HashMap::new();
    let mut arguments = arguments.peekable();
    while let Some(name) = arguments.next() {
        if !name.starts_with("--") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unexpected argument {name}"),
            ));
        }
        let value = arguments.next().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("{name} needs a value"))
        })?;
        options.insert(name, value);
    }
    Ok(options)
}

fn required<'a>(options: &'a HashMap<String, String>, name: &str) -> io::Result<&'a str> {
    options.get(name).map(String::as_str).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("missing required option {name}"),
        )
    })
}

fn required_path(options: &HashMap<String, String>, name: &str) -> io::Result<PathBuf> {
    Ok(PathBuf::from(required(options, name)?))
}

fn write_status(path: &Path, status: &DriverStatus<'_>) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "status path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("json.tmp");
    let payload = serde_json::to_vec_pretty(status).map_err(io::Error::other)?;
    fs::write(&temporary, payload)?;
    fs::rename(temporary, path)
}
