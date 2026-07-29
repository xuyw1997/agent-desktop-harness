use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use adh_cli::sha256::{hex, Sha256};
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use serde::Deserialize;

const BUNDLE_MAGIC: &[u8; 8] = b"ADHBNDL2";
const FOOTER_MAGIC: &[u8; 8] = b"ADHINST1";
const FOOTER_SIZE: u64 = 56;
const MAX_METADATA_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 100_000;
const MAX_UNCOMPRESSED_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct BundleManifest {
    schema_version: u32,
    adh_version: String,
    compression: String,
    files: Vec<BundleFile>,
}

#[derive(Debug, Deserialize)]
struct BundleFile {
    path: String,
    size: u64,
    compressed_size: u64,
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
        let data_start = stream.stream_position()?;
        let data_length = bundle_end
            .checked_sub(data_start)
            .ok_or_else(|| invalid_data("installer payload data bounds are invalid"))?;
        validate_manifest(&manifest, data_length)?;
        fs::create_dir_all(destination)?;
        let mut compressed_buffer = vec![0_u8; 1024 * 1024];
        let mut uncompressed_buffer = vec![0_u8; 1024 * 1024];
        for file in &manifest.files {
            let relative = safe_relative_path(&file.path)?;
            let output = destination.join(relative);
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut target = File::create(&output)?;
            let actual = extract_deflate_file(
                &mut stream,
                &mut target,
                file,
                &mut compressed_buffer,
                &mut uncompressed_buffer,
            )?;
            target.flush()?;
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

fn extract_deflate_file(
    stream: &mut File,
    target: &mut File,
    file: &BundleFile,
    input: &mut [u8],
    output: &mut [u8],
) -> io::Result<String> {
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut compressed_remaining = file.compressed_size;
    let mut uncompressed_remaining = file.size;
    let mut input_start = 0_usize;
    let mut input_end = 0_usize;
    let mut digest = Sha256::new();

    loop {
        if input_start == input_end && compressed_remaining > 0 {
            let count = usize::try_from(compressed_remaining.min(input.len() as u64))
                .expect("bounded compressed payload chunk size");
            stream.read_exact(&mut input[..count])?;
            input_start = 0;
            input_end = count;
            compressed_remaining -= count as u64;
        }

        let output_limit = usize::try_from(
            uncompressed_remaining
                .saturating_add(1)
                .min(output.len() as u64),
        )
        .expect("bounded decompressed payload chunk size");
        let finish = input_start == input_end && compressed_remaining == 0;
        let result = inflate(
            &mut state,
            &input[input_start..input_end],
            &mut output[..output_limit],
            if finish {
                MZFlush::Finish
            } else {
                MZFlush::None
            },
        );
        input_start += result.bytes_consumed;
        if result.bytes_written as u64 > uncompressed_remaining {
            return Err(invalid_data(format!(
                "installer payload file exceeds its declared size: {}",
                file.path
            )));
        }
        if result.bytes_written > 0 {
            target.write_all(&output[..result.bytes_written])?;
            digest.update(&output[..result.bytes_written]);
            uncompressed_remaining -= result.bytes_written as u64;
        }

        match result.status {
            Ok(MZStatus::StreamEnd) => {
                if input_start != input_end || compressed_remaining != 0 {
                    return Err(invalid_data(format!(
                        "installer payload file contains trailing compressed data: {}",
                        file.path
                    )));
                }
                if uncompressed_remaining != 0 {
                    return Err(invalid_data(format!(
                        "installer payload file ended before its declared size: {}",
                        file.path
                    )));
                }
                return Ok(hex(&digest.finalize()));
            }
            Ok(MZStatus::Ok) => {}
            Ok(MZStatus::NeedDict) => {
                return Err(invalid_data(format!(
                    "installer payload file requires an unsupported dictionary: {}",
                    file.path
                )));
            }
            Err(error) => {
                return Err(invalid_data(format!(
                    "installer payload file decompression failed for {}: {error:?}",
                    file.path
                )));
            }
        }

        if result.bytes_consumed == 0 && result.bytes_written == 0 && finish {
            return Err(invalid_data(format!(
                "installer payload file is truncated: {}",
                file.path
            )));
        }
    }
}

fn validate_manifest(manifest: &BundleManifest, data_length: u64) -> io::Result<()> {
    if manifest.schema_version != 2 {
        return Err(invalid_data("unsupported installer payload schema"));
    }
    if manifest.compression != "deflate" {
        return Err(invalid_data("unsupported installer payload compression"));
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
    let mut compressed_bytes = 0_u64;
    let mut uncompressed_bytes = 0_u64;
    for file in &manifest.files {
        safe_relative_path(&file.path)?;
        if file.compressed_size == 0 {
            return Err(invalid_data(format!(
                "invalid compressed size for payload file {}",
                file.path
            )));
        }
        compressed_bytes = compressed_bytes
            .checked_add(file.compressed_size)
            .ok_or_else(|| invalid_data("installer compressed payload size overflow"))?;
        uncompressed_bytes = uncompressed_bytes
            .checked_add(file.size)
            .ok_or_else(|| invalid_data("installer uncompressed payload size overflow"))?;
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
    if compressed_bytes != data_length {
        return Err(invalid_data(
            "installer compressed payload length does not match metadata",
        ));
    }
    if uncompressed_bytes > MAX_UNCOMPRESSED_BYTES {
        return Err(invalid_data(
            "installer uncompressed payload exceeds the safety limit",
        ));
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
