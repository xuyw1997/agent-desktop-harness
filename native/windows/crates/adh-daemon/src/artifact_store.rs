use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use adh_protocol::{ArtifactRef, ArtifactType};

use crate::DataRoot;

const ARTIFACT_RETENTION_SECONDS: u64 = 30 * 24 * 60 * 60;

#[derive(Clone)]
struct ArtifactRecord {
    reference: ArtifactRef,
    created_at: u64,
}

pub struct ArtifactStore {
    data_root: DataRoot,
    next_id: AtomicU64,
    records: Mutex<HashMap<String, ArtifactRecord>>,
    retention_seconds: u64,
}

impl ArtifactStore {
    #[must_use]
    pub fn new(data_root: DataRoot) -> Self {
        Self::with_retention(data_root, ARTIFACT_RETENTION_SECONDS)
    }

    #[must_use]
    fn with_retention(data_root: DataRoot, retention_seconds: u64) -> Self {
        Self {
            data_root,
            next_id: AtomicU64::new(1),
            records: Mutex::new(HashMap::new()),
            retention_seconds,
        }
    }

    pub fn allocate(&self, extension: &str) -> io::Result<(String, PathBuf)> {
        validate_extension(extension)?;
        loop {
            let sequence = self.next_id.fetch_add(1, Ordering::Relaxed);
            let id = format!("artifact_{}_{sequence:08}", std::process::id());
            let path = self
                .data_root
                .allocate_under("artifacts", &format!("{id}.{extension}"))?;
            if !path.exists() && !path.with_extension(format!("{extension}.tmp")).exists() {
                return Ok((id, path));
            }
        }
    }

    pub fn write_atomic(
        &self,
        extension: &str,
        bytes: &[u8],
        kind: ArtifactType,
        media_type: Option<String>,
        truncated: bool,
    ) -> io::Result<ArtifactRef> {
        let (id, path) = self.allocate(extension)?;
        let temporary = path.with_extension(format!("{extension}.tmp"));
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &path)?;
        self.register_at(id, path, kind, media_type, truncated, epoch_seconds())
    }

    pub fn register_existing(
        &self,
        id: String,
        path: PathBuf,
        kind: ArtifactType,
        media_type: Option<String>,
        truncated: bool,
    ) -> io::Result<ArtifactRef> {
        self.register_at(id, path, kind, media_type, truncated, epoch_seconds())
    }

    fn register_at(
        &self,
        id: String,
        path: PathBuf,
        kind: ArtifactType,
        media_type: Option<String>,
        truncated: bool,
        now: u64,
    ) -> io::Result<ArtifactRef> {
        ensure_under(&path, &self.data_root.artifacts())?;
        let metadata = fs::metadata(&path)?;
        let reference = ArtifactRef {
            id: id.clone(),
            kind,
            media_type,
            path: Some(path.to_string_lossy().into_owned()),
            size_bytes: Some(metadata.len()),
            sha256: None,
            redacted: false,
            truncated,
        };
        let mut records = self
            .records
            .lock()
            .map_err(|_| io::Error::other("artifact store lock poisoned"))?;
        records.insert(
            id,
            ArtifactRecord {
                reference: reference.clone(),
                created_at: now,
            },
        );
        Ok(reference)
    }

    pub fn cleanup(&self) -> io::Result<Vec<ArtifactRef>> {
        self.cleanup_at(epoch_seconds())
    }

    pub fn get(&self, id: &str) -> io::Result<Option<ArtifactRef>> {
        if id.is_empty() || id.contains('/') || id.contains('\\') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact id must be opaque and must not contain path separators",
            ));
        }
        let mut records = self
            .records
            .lock()
            .map_err(|_| io::Error::other("artifact store lock poisoned"))?;
        self.discover_existing(&mut records)?;
        Ok(records.get(id).map(|record| record.reference.clone()))
    }

    fn cleanup_at(&self, now: u64) -> io::Result<Vec<ArtifactRef>> {
        let mut records = self
            .records
            .lock()
            .map_err(|_| io::Error::other("artifact store lock poisoned"))?;
        self.discover_existing(&mut records)?;
        let expired = records
            .iter()
            .filter(|(_, record)| now.saturating_sub(record.created_at) >= self.retention_seconds)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        let mut deleted = Vec::new();
        for id in expired {
            if let Some(record) = records.remove(&id) {
                if let Some(path) = record.reference.path.as_deref() {
                    match fs::remove_file(path) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                }
                deleted.push(record.reference);
            }
        }
        Ok(deleted)
    }

    fn discover_existing(&self, records: &mut HashMap<String, ArtifactRecord>) -> io::Result<()> {
        for entry in fs::read_dir(self.data_root.artifacts())? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file()
                || path.extension().and_then(|value| value.to_str()) == Some("tmp")
            {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|value| value.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if records.contains_key(&id) {
                continue;
            }
            let metadata = entry.metadata()?;
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            let (kind, media_type) = inferred_type(extension);
            let created_at = metadata
                .modified()
                .ok()
                .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
                .map_or_else(epoch_seconds, |value| value.as_secs());
            records.insert(
                id.clone(),
                ArtifactRecord {
                    reference: ArtifactRef {
                        id,
                        kind,
                        media_type,
                        path: Some(path.to_string_lossy().into_owned()),
                        size_bytes: Some(metadata.len()),
                        sha256: None,
                        redacted: false,
                        truncated: false,
                    },
                    created_at,
                },
            );
        }
        Ok(())
    }
}

fn inferred_type(extension: &str) -> (ArtifactType, Option<String>) {
    match extension.to_ascii_lowercase().as_str() {
        "bmp" => (ArtifactType::Image, Some("image/bmp".into())),
        "png" => (ArtifactType::Image, Some("image/png".into())),
        "json" => (ArtifactType::Tree, Some("application/json".into())),
        "jsonl" => (ArtifactType::Jsonl, Some("application/x-ndjson".into())),
        "txt" => (ArtifactType::Text, Some("text/plain".into())),
        _ => (ArtifactType::File, None),
    }
}

fn validate_extension(extension: &str) -> io::Result<()> {
    if extension.is_empty()
        || extension.contains('/')
        || extension.contains('\\')
        || extension.contains('.')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "artifact extension must be a bare extension",
        ));
    }
    Ok(())
}

fn ensure_under(path: &Path, root: &Path) -> io::Result<()> {
    if path.parent() != Some(root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "artifact path must be a direct child of the artifact root",
        ));
    }
    Ok(())
}

fn epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use adh_protocol::ArtifactType;

    use super::{inferred_type, ArtifactStore, ARTIFACT_RETENTION_SECONDS};
    use crate::DataRoot;

    fn store(retention: u64) -> (std::path::PathBuf, ArtifactStore) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("adh-artifacts-{unique}"));
        let data = DataRoot::initialize(root.clone()).unwrap();
        (root, ArtifactStore::with_retention(data, retention))
    }

    #[test]
    fn production_retention_is_thirty_days() {
        assert_eq!(ARTIFACT_RETENTION_SECONDS, 30 * 24 * 60 * 60);
    }

    #[test]
    fn png_artifacts_are_rediscovered_as_images() {
        assert_eq!(
            inferred_type("png"),
            (ArtifactType::Image, Some("image/png".into()))
        );
    }

    #[test]
    fn writes_atomically_and_deletes_only_after_independent_retention() {
        let (root, store) = store(10);
        let (id, path) = store.allocate("txt").unwrap();
        fs::write(&path, b"tree").unwrap();
        let artifact = store
            .register_at(
                id,
                path.clone(),
                ArtifactType::Tree,
                Some("text/plain".into()),
                false,
                5,
            )
            .unwrap();
        assert_eq!(artifact.size_bytes, Some(4));
        assert!(store.cleanup_at(14).unwrap().is_empty());
        assert_eq!(store.cleanup_at(15).unwrap().len(), 1);
        assert!(!path.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn allocation_never_escapes_data_root() {
        let (root, store) = store(10);
        assert!(store.allocate("../txt").is_err());
        let artifact = store
            .write_atomic(
                "txt",
                b"safe",
                ArtifactType::Text,
                Some("text/plain".into()),
                false,
            )
            .unwrap();
        assert!(artifact
            .path
            .as_deref()
            .is_some_and(|path| path.starts_with(root.to_string_lossy().as_ref())));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn get_uses_opaque_ids_and_rediscovers_files() {
        let (root, first) = store(10);
        let artifact = first
            .write_atomic(
                "txt",
                b"stable",
                ArtifactType::Text,
                Some("text/plain".into()),
                false,
            )
            .unwrap();
        assert_eq!(first.get(&artifact.id).unwrap(), Some(artifact.clone()));
        assert!(first.get("../escape").is_err());
        drop(first);

        let data = DataRoot::initialize(root.clone()).unwrap();
        let restarted = ArtifactStore::with_retention(data, 10);
        assert_eq!(
            restarted.get(&artifact.id).unwrap().unwrap().id,
            artifact.id
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restart_rediscovers_existing_artifacts_for_retention_cleanup() {
        let (root, first) = store(0);
        let artifact = first
            .write_atomic(
                "txt",
                b"survives daemon memory",
                ArtifactType::Text,
                Some("text/plain".into()),
                false,
            )
            .unwrap();
        let path = std::path::PathBuf::from(artifact.path.unwrap());
        drop(first);
        let data = DataRoot::initialize(root.clone()).unwrap();
        let restarted = ArtifactStore::with_retention(data, 0);
        assert_eq!(restarted.cleanup().unwrap().len(), 1);
        assert!(!path.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn allocation_skips_existing_ids_after_pid_reuse() {
        let (root, store) = store(10);
        let occupied =
            root.join("artifacts")
                .join(format!("artifact_{}_{:08}.txt", std::process::id(), 1));
        fs::write(&occupied, b"old daemon").unwrap();
        let (_, allocated) = store.allocate("txt").unwrap();
        assert_ne!(allocated, occupied);
        fs::remove_dir_all(root).unwrap();
    }
}
