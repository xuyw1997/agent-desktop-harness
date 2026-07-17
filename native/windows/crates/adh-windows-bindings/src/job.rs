use std::io;
use std::process::Child;

use crate::{sys, OwnedHandle};

/// A Job Object configured to terminate every assigned child when dropped.
pub struct ProcessJob(OwnedHandle);

impl ProcessJob {
    pub fn kill_on_close() -> io::Result<Self> {
        sys::create_kill_on_close_job().map(Self)
    }

    pub fn assign(&self, child: &Child) -> io::Result<()> {
        sys::assign_process_to_job(&self.0, child)
    }
}
