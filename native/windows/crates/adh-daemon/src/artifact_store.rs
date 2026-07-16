use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::DataRoot;

pub struct ArtifactStore {
    data_root: DataRoot,
    next_id: AtomicU64,
}

impl ArtifactStore {
    #[must_use]
    pub fn new(data_root: DataRoot) -> Self {
        Self {
            data_root,
            next_id: AtomicU64::new(1),
        }
    }

    pub fn allocate(&self, extension: &str) -> io::Result<(String, PathBuf)> {
        if extension.contains('/') || extension.contains('\\') || extension.contains('.') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact extension must be a bare extension",
            ));
        }
        let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("artifact_{sequence:08}");
        let path = self
            .data_root
            .allocate_under("artifacts", &format!("{id}.{extension}"))?;
        Ok((id, path))
    }
}
