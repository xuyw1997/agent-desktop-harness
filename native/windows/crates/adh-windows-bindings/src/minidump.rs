use std::io;
use std::path::Path;

use crate::sys;

pub fn write_minidump(path: &Path) -> io::Result<()> {
    sys::write_current_process_minidump(path)
}
