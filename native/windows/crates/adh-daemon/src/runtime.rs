use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use adh_protocol::VersionIdentity;
use serde::{Deserialize, Serialize};

pub const DEV_RUNTIME_MANIFEST_NAME: &str = "runtime-manifest.dev.json";
pub const RELEASE_RUNTIME_MANIFEST_NAME: &str = "runtime-manifest.json";
pub const RUNTIME_MANIFEST_NAME: &str = DEV_RUNTIME_MANIFEST_NAME;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RuntimeManifest {
    pub adh_version: String,
    pub runtime_id: String,
    pub target: String,
    pub provider: String,
    pub python_version: String,
    pub python_abi: String,
}

impl RuntimeManifest {
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    #[must_use]
    pub fn identity(&self) -> VersionIdentity {
        VersionIdentity {
            adh_version: self.adh_version.clone(),
            runtime_id: self.runtime_id.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstallLayout {
    pub install_root: PathBuf,
    pub data_root: PathBuf,
    pub manifest_path: PathBuf,
}

impl InstallLayout {
    pub fn from_current_executable() -> io::Result<Self> {
        let executable = normalize_windows_path(fs::canonicalize(env::current_exe()?)?);
        let install_root = executable
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "executable has no parent"))?
            .to_path_buf();
        let manifest_path = find_manifest(&install_root)?;
        Ok(Self {
            install_root,
            data_root: data_root()?,
            manifest_path,
        })
    }

    #[must_use]
    pub fn cli_path(&self) -> PathBuf {
        self.install_root.join("adh.exe")
    }

    #[must_use]
    pub fn daemon_path(&self) -> PathBuf {
        self.install_root.join("adhd.exe")
    }

    #[must_use]
    pub fn driver_path(&self) -> PathBuf {
        self.install_root.join("adh-windows-driver.exe")
    }

    #[must_use]
    pub fn python_worker_path(&self) -> PathBuf {
        self.install_root.join("adh-python-worker.exe")
    }

    #[must_use]
    pub fn python_runtime_path(&self) -> PathBuf {
        self.install_root.join("python-runtime")
    }

    #[must_use]
    pub fn is_development(&self) -> bool {
        self.manifest_path.file_name() == Some(OsStr::new(DEV_RUNTIME_MANIFEST_NAME))
    }

    #[must_use]
    pub fn release_install_channel(&self) -> String {
        if let Ok(channel) = env::var("ADH_INSTALL_CHANNEL") {
            if matches!(
                channel.as_str(),
                "windows_zip" | "windows_npm" | "windows_installer"
            ) {
                return channel;
            }
        }
        let marker = self
            .install_root
            .parent()
            .filter(|_| self.install_root.file_name() == Some(OsStr::new("payload")))
            .map(|parent| parent.join("install.json"))
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| {
                value
                    .get("channel")
                    .and_then(|item| item.as_str())
                    .map(str::to_owned)
            });
        match marker.as_deref() {
            Some("windows_installer") => "windows_installer".into(),
            _ => "windows_zip".into(),
        }
    }
}

#[must_use]
pub fn normalize_windows_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

pub fn dev_install_root() -> io::Result<PathBuf> {
    let local_app_data = env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local_app_data).join("ADH Dev"))
}

pub fn validate_dev_install_root(path: &Path) -> io::Result<()> {
    let expected = dev_install_root()?;
    if path != expected || path.file_name() != Some(OsStr::new("ADH Dev")) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to replace unexpected install root {}",
                path.display()
            ),
        ));
    }
    Ok(())
}

pub fn data_root() -> io::Result<PathBuf> {
    if let Some(root) = env::var_os("ADH_DATA_ROOT") {
        return Ok(PathBuf::from(root));
    }
    let local_app_data = env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local_app_data).join("ADH"))
}

pub fn find_manifest(start: &Path) -> io::Result<PathBuf> {
    for name in [RELEASE_RUNTIME_MANIFEST_NAME, DEV_RUNTIME_MANIFEST_NAME] {
        let direct = start.join(name);
        if direct.is_file() {
            return Ok(direct);
        }
    }
    for ancestor in start.ancestors() {
        for name in [RELEASE_RUNTIME_MANIFEST_NAME, DEV_RUNTIME_MANIFEST_NAME] {
            let candidate = ancestor.join("packaging").join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "cannot locate {RELEASE_RUNTIME_MANIFEST_NAME} or {DEV_RUNTIME_MANIFEST_NAME} from {}",
            start.display()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use std::{env, path::PathBuf};

    use super::{normalize_windows_path, validate_dev_install_root, InstallLayout};

    #[test]
    fn current_executable_resolution_does_not_depend_on_cwd() {
        let original = env::current_dir().unwrap();
        env::set_current_dir(env::temp_dir()).unwrap();
        let layout = InstallLayout::from_current_executable();
        env::set_current_dir(original).unwrap();
        assert!(layout.is_ok());
    }

    #[test]
    fn report_paths_do_not_expose_verbatim_prefixes() {
        assert_eq!(
            normalize_windows_path(PathBuf::from(r"\\?\C:\Users\dev\ADH Dev")),
            PathBuf::from(r"C:\Users\dev\ADH Dev")
        );
        assert_eq!(
            normalize_windows_path(PathBuf::from(r"\\?\UNC\server\share\adh.exe")),
            PathBuf::from(r"\\server\share\adh.exe")
        );
    }

    #[test]
    fn installer_refuses_any_noncanonical_target() {
        assert!(validate_dev_install_root(&PathBuf::from(r"C:\Temp\ADH Dev")).is_err());
    }
}
