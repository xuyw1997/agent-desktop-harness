use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use adh_cli::sha256::{hex, Sha256};
use serde::Deserialize;

const BUNDLE_MAGIC: &[u8; 8] = b"ADHBNDL1";
const FOOTER_MAGIC: &[u8; 8] = b"ADHINST1";
const FOOTER_SIZE: u64 = 56;
const MAX_METADATA_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 100_000;

#[derive(Debug, Deserialize)]
struct BundleManifest {
    schema_version: u32,
    adh_version: String,
    files: Vec<BundleFile>,
}

#[derive(Debug, Deserialize)]
struct BundleFile {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug)]
pub struct EmbeddedBundle {
    executable: PathBuf,
    offset: u64,
    length: u64,
    sha256: [u8; 32],
}

impl EmbeddedBundle {
    pub fn open_current() -> io::Result<Self> {
        let executable = fs::canonicalize(std::env::current_exe()?)?;
        let mut stream = File::open(&executable)?;
        let file_size = stream.metadata()?.len();
        if file_size < FOOTER_SIZE {
            return Err(invalid_data("installer payload footer is missing"));
        }
        stream.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;
        let mut footer = [0_u8; FOOTER_SIZE as usize];
        stream.read_exact(&mut footer)?;
        if &footer[..8] != FOOTER_MAGIC {
            return Err(invalid_data(
                "installer payload footer has an invalid magic value",
            ));
        }
        let offset = u64::from_le_bytes(footer[8..16].try_into().expect("footer offset"));
        let length = u64::from_le_bytes(footer[16..24].try_into().expect("footer length"));
        let mut sha256 = [0_u8; 32];
        sha256.copy_from_slice(&footer[24..56]);
        let expected_size = offset
            .checked_add(length)
            .and_then(|value| value.checked_add(FOOTER_SIZE))
            .ok_or_else(|| invalid_data("installer payload bounds overflow"))?;
        if offset == 0 || length < 16 || expected_size != file_size {
            return Err(invalid_data("installer payload bounds are invalid"));
        }
        Ok(Self {
            executable,
            offset,
            length,
            sha256,
        })
    }

    pub fn verify(&self) -> io::Result<()> {
        let mut stream = File::open(&self.executable)?;
        stream.seek(SeekFrom::Start(self.offset))?;
        let mut remaining = self.length;
        let mut digest = Sha256::new();
        let mut buffer = vec![0_u8; 1024 * 1024];
        while remaining > 0 {
            let count = usize::try_from(remaining.min(buffer.len() as u64))
                .expect("bounded bundle chunk size");
            stream.read_exact(&mut buffer[..count])?;
            digest.update(&buffer[..count]);
            remaining -= count as u64;
        }
        if digest.finalize() != self.sha256 {
            return Err(invalid_data("installer payload checksum does not match"));
        }
        Ok(())
    }

    pub fn extract_payload(&self, destination: &Path) -> io::Result<String> {
        self.verify()?;
        let mut stream = File::open(&self.executable)?;
        stream.seek(SeekFrom::Start(self.offset))?;
        let bundle_end = self.offset + self.length;
        let mut magic = [0_u8; 8];
        stream.read_exact(&mut magic)?;
        if &magic != BUNDLE_MAGIC {
            return Err(invalid_data(
                "installer payload header has an invalid magic value",
            ));
        }
        let metadata_length = read_u64(&mut stream)?;
        if metadata_length == 0 || metadata_length > MAX_METADATA_BYTES {
            return Err(invalid_data("installer payload metadata length is invalid"));
        }
        let mut metadata = vec![0_u8; metadata_length as usize];
        stream.read_exact(&mut metadata)?;
        let manifest: BundleManifest = serde_json::from_slice(&metadata).map_err(|error| {
            invalid_data(format!("invalid installer payload metadata: {error}"))
        })?;
        validate_manifest(&manifest)?;
        fs::create_dir_all(destination)?;
        for file in &manifest.files {
            let relative = safe_relative_path(&file.path)?;
            let output = destination.join(relative);
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut target = File::create(&output)?;
            let mut remaining = file.size;
            let mut digest = Sha256::new();
            let mut buffer = vec![0_u8; 1024 * 1024];
            while remaining > 0 {
                let count = usize::try_from(remaining.min(buffer.len() as u64))
                    .expect("bounded payload chunk size");
                stream.read_exact(&mut buffer[..count])?;
                target.write_all(&buffer[..count])?;
                digest.update(&buffer[..count]);
                remaining -= count as u64;
            }
            target.flush()?;
            let actual = hex(&digest.finalize());
            if actual != file.sha256 {
                return Err(invalid_data(format!(
                    "installer payload file checksum mismatch: {}",
                    file.path
                )));
            }
        }
        if stream.stream_position()? != bundle_end {
            return Err(invalid_data(
                "installer payload contains undeclared trailing data",
            ));
        }
        Ok(manifest.adh_version)
    }

    pub fn write_uninstaller_stub(&self, destination: &Path) -> io::Result<()> {
        let mut source = File::open(&self.executable)?;
        let mut target = File::create(destination)?;
        let mut remaining = self.offset;
        let mut buffer = vec![0_u8; 1024 * 1024];
        while remaining > 0 {
            let count = usize::try_from(remaining.min(buffer.len() as u64))
                .expect("bounded installer chunk size");
            source.read_exact(&mut buffer[..count])?;
            target.write_all(&buffer[..count])?;
            remaining -= count as u64;
        }
        target.flush()
    }
}

fn validate_manifest(manifest: &BundleManifest) -> io::Result<()> {
    if manifest.schema_version != 1 {
        return Err(invalid_data("unsupported installer payload schema"));
    }
    if manifest.adh_version != env!("CARGO_PKG_VERSION") {
        return Err(invalid_data(format!(
            "installer version {} does not match payload version {}",
            env!("CARGO_PKG_VERSION"),
            manifest.adh_version
        )));
    }
    if manifest.files.is_empty() || manifest.files.len() > MAX_FILES {
        return Err(invalid_data("installer payload file count is invalid"));
    }
    let mut previous: Option<&str> = None;
    let mut seen = BTreeSet::new();
    for file in &manifest.files {
        safe_relative_path(&file.path)?;
        if file.sha256.len() != 64
            || !file
                .sha256
                .bytes()
                .all(|value| value.is_ascii_hexdigit() && !value.is_ascii_uppercase())
        {
            return Err(invalid_data(format!(
                "invalid checksum for payload file {}",
                file.path
            )));
        }
        if previous.is_some_and(|value| value >= file.path.as_str()) || !seen.insert(&file.path) {
            return Err(invalid_data(
                "installer payload paths are not unique and sorted",
            ));
        }
        previous = Some(&file.path);
    }
    Ok(())
}

fn safe_relative_path(value: &str) -> io::Result<PathBuf> {
    if value.is_empty() || value.contains('\\') || value.contains(':') {
        return Err(invalid_data(format!(
            "unsafe installer payload path: {value}"
        )));
    }
    let path = Path::new(value);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(invalid_data(format!(
            "unsafe installer payload path: {value}"
        )));
    }
    Ok(path.to_path_buf())
}

fn read_u64(stream: &mut File) -> io::Result<u64> {
    let mut bytes = [0_u8; 8];
    stream.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
