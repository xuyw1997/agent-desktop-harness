use std::process::ExitCode;

use adh_daemon::{DaemonConfig, DaemonHost, DataRoot, InstallLayout};
use adh_windows_bindings::install_crash_handler;

fn main() -> ExitCode {
    let layout = InstallLayout::from_current_executable().ok();
    let data_root = layout
        .as_ref()
        .and_then(|layout| DataRoot::initialize(layout.data_root.clone()).ok());
    let crash_root = data_root
        .as_ref()
        .map(DataRoot::crash)
        .unwrap_or_else(|| std::env::temp_dir().join("ADH-crash"));
    install_crash_handler("adhd", &crash_root);
    match DaemonConfig::from_current_executable().and_then(|config| DaemonHost::new(config).run()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if let Some(data) = data_root {
                let _ = std::fs::write(
                    data.logs().join("adhd.bootstrap-error.log"),
                    format!("adhd: {error}\n"),
                );
            }
            ExitCode::FAILURE
        }
    }
}
