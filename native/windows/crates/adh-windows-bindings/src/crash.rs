use std::backtrace::Backtrace;
use std::fs;
use std::path::Path;

use crate::write_minidump;

pub fn install_crash_handler(component: &'static str, crash_root: &Path) {
    let root = crash_root.to_path_buf();
    std::panic::set_hook(Box::new(move |panic| {
        let payload = format!("{panic}\n\n{:?}\n", Backtrace::force_capture());
        let _ = write_crash_evidence(component, &root, &payload);
    }));
}

pub fn write_crash_evidence(
    component: &str,
    crash_root: &Path,
    diagnostic_text: &str,
) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    fs::create_dir_all(crash_root)?;
    let pid = std::process::id();
    let stem = format!("{component}-{pid}");
    let text_path = crash_root.join(format!("{stem}.txt"));
    let dump_path = crash_root.join(format!("{stem}.dmp"));
    fs::write(&text_path, diagnostic_text)?;
    write_minidump(&dump_path)?;
    Ok((text_path, dump_path))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::write_crash_evidence;

    #[test]
    fn writes_backtrace_text_and_nonempty_minidump() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("adh-crash-evidence-{unique}"));
        let (text, dump) =
            write_crash_evidence("adh-test", &root, "synthetic Rust backtrace").unwrap();
        assert_eq!(
            fs::read_to_string(text).unwrap(),
            "synthetic Rust backtrace"
        );
        assert!(fs::metadata(dump).unwrap().len() > 0);
        fs::remove_dir_all(root).unwrap();
    }
}
