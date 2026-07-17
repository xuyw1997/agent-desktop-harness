use std::path::PathBuf;

use serde_json::{json, Value};

use crate::{DataRoot, InstallLayout};

pub fn native_diagnostics(layout: &InstallLayout, data_root: &DataRoot) -> Value {
    json!({
        "crash_root": data_root.crash(),
        "rust_backtrace": "captured_on_panic",
        "minidump": "enabled",
        "pdb": pdb_mapping(layout),
        "build_identity": if cfg!(debug_assertions) { "debug" } else { "release" },
    })
}

fn pdb_mapping(layout: &InstallLayout) -> Vec<Value> {
    [
        ("adh.exe", "adh.pdb"),
        ("adhd.exe", "adhd.pdb"),
        ("adh-windows-driver.exe", "adh_windows_driver.pdb"),
        ("adh-python-worker.exe", "adh_python_worker.pdb"),
    ]
    .into_iter()
    .map(|(binary, pdb)| {
        let path: PathBuf = layout.install_root.join("symbols").join(pdb);
        json!({
            "binary": layout.install_root.join(binary),
            "pdb": path,
            "present": path.is_file(),
        })
    })
    .collect()
}
