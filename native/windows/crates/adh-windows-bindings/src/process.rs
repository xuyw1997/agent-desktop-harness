use std::io;
use std::path::Path;

use crate::sys;

/// Starts a background process without inheriting any caller handles.
///
/// Shell stdout/stderr redirection handles must reach EOF as soon as the
/// native bootstrap launcher exits.
pub fn spawn_process_no_inherit(executable: &Path, current_directory: &Path) -> io::Result<u32> {
    sys::create_process_no_inherit(executable, current_directory)
}
