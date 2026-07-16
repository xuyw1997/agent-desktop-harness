use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DataRoot {
    root: PathBuf,
}

impl DataRoot {
    pub fn initialize(root: PathBuf) -> io::Result<Self> {
        for directory in [
            "logs",
            "cache",
            "temp",
            "sessions",
            "robot-output",
            "artifacts",
            "crash",
        ] {
            fs::create_dir_all(root.join(directory))?;
        }
        Ok(Self { root })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    #[must_use]
    pub fn sessions(&self) -> PathBuf {
        self.root.join("sessions")
    }

    #[must_use]
    pub fn artifacts(&self) -> PathBuf {
        self.root.join("artifacts")
    }

    #[must_use]
    pub fn crash(&self) -> PathBuf {
        self.root.join("crash")
    }

    pub fn allocate_under(&self, category: &str, file_name: &str) -> io::Result<PathBuf> {
        if category.contains('/')
            || category.contains('\\')
            || file_name.contains('/')
            || file_name.contains('\\')
            || category == ".."
            || file_name == ".."
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "data-root allocation must be a direct child",
            ));
        }
        let directory = self.root.join(category);
        fs::create_dir_all(&directory)?;
        Ok(directory.join(file_name))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::DataRoot;

    #[test]
    fn creates_all_writable_paths_under_one_data_root() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("adh-data-root-{unique}"));
        let data = DataRoot::initialize(root.clone()).unwrap();
        for child in [data.logs(), data.sessions(), data.artifacts(), data.crash()] {
            assert!(child.starts_with(&root));
            assert!(child.is_dir());
        }
        assert!(data.allocate_under("../escape", "x").is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
