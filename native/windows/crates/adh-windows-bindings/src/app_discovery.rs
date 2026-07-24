use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::mem::zeroed;
use std::path::{Path, PathBuf};

use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::{SearchPathW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppLaunchKind {
    Executable,
    Aumid,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledApp {
    pub canonical_id: String,
    pub name: String,
    pub target: String,
    pub kind: AppLaunchKind,
}

pub fn discover_installed_apps() -> io::Result<Vec<InstalledApp>> {
    let mut apps = BTreeMap::<String, InstalledApp>::new();
    for app in start_menu_apps()
        .into_iter()
        .chain(app_path_apps())
        .chain(packaged_apps())
    {
        let key = app.canonical_id.to_lowercase();
        match apps.get(&key) {
            Some(existing) if existing.name.len() >= app.name.len() => {}
            _ => {
                apps.insert(key, app);
            }
        }
    }
    Ok(apps.into_values().collect())
}

pub fn search_path_executable(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    let name = wide(name);
    let extension = wide(".exe");
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: all strings are NUL-terminated and buffer is writable.
    let length = unsafe {
        SearchPathW(
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            PCWSTR(extension.as_ptr()),
            Some(&mut buffer),
            None,
        )
    } as usize;
    (length > 0 && length < buffer.len()).then(|| String::from_utf16_lossy(&buffer[..length]))
}

fn start_menu_apps() -> Vec<InstalledApp> {
    let roots = [
        std::env::var_os("APPDATA")
            .map(|root| PathBuf::from(root).join(r"Microsoft\Windows\Start Menu\Programs")),
        std::env::var_os("PROGRAMDATA")
            .map(|root| PathBuf::from(root).join(r"Microsoft\Windows\Start Menu\Programs")),
    ];
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninitialize = initialized.is_ok();
    let mut result = Vec::new();
    for root in roots.into_iter().flatten() {
        collect_start_menu(&root, &mut result);
    }
    if should_uninitialize {
        unsafe { CoUninitialize() };
    }
    result
}

fn collect_start_menu(root: &Path, result: &mut Vec<InstalledApp>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_start_menu(&path, result);
            continue;
        }
        let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default();
        let target = if extension.eq_ignore_ascii_case("lnk") {
            resolve_shortcut(&path)
        } else if extension.eq_ignore_ascii_case("exe") {
            Some(path.display().to_string())
        } else {
            None
        };
        let Some(target) = target.filter(|value| executable_target(value)) else {
            continue;
        };
        let name = path
            .file_stem()
            .and_then(OsStr::to_str)
            .unwrap_or_else(|| executable_name(&target))
            .to_owned();
        result.push(executable_app(name, target));
    }
}

fn resolve_shortcut(path: &Path) -> Option<String> {
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()? };
    let persist: IPersistFile = link.cast().ok()?;
    let shortcut = wide(path.as_os_str());
    unsafe { persist.Load(PCWSTR(shortcut.as_ptr()), STGM_READ).ok()? };
    let mut arguments = vec![0u16; 32_768];
    unsafe { link.GetArguments(&mut arguments).ok()? };
    let argument_length = arguments
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(arguments.len());
    if !String::from_utf16_lossy(&arguments[..argument_length])
        .trim()
        .is_empty()
    {
        // AppRef has no shortcut-argument identity. Advertising this link as
        // only its executable would launch a different application mode.
        return None;
    }
    let mut target = vec![0u16; 32_768];
    let mut data: WIN32_FIND_DATAW = unsafe { zeroed() };
    unsafe {
        link.GetPath(&mut target, &mut data, SLGP_RAWPATH.0 as u32)
            .ok()?;
    }
    let length = target
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(target.len());
    (length > 0).then(|| String::from_utf16_lossy(&target[..length]))
}

fn app_path_apps() -> Vec<InstalledApp> {
    const ROOTS: [(HKEY, &str); 3] = [
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\App Paths",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\App Paths",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
        ),
    ];
    let mut result = Vec::new();
    for (root, path) in ROOTS {
        enumerate_app_path_root(root, path, &mut result);
    }
    result
}

fn enumerate_app_path_root(root: HKEY, path: &str, result: &mut Vec<InstalledApp>) {
    let path = wide(path);
    let mut key = HKEY::default();
    let opened = unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key) };
    if opened != ERROR_SUCCESS {
        return;
    }
    let mut index = 0;
    loop {
        let mut name = vec![0u16; 512];
        let mut length = (name.len() - 1) as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                PWSTR(name.as_mut_ptr()),
                &mut length,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == ERROR_SUCCESS {
            name.truncate(length as usize);
            let subkey = String::from_utf16_lossy(&name);
            if let Some(target) =
                registry_default_string(key, &subkey).filter(|value| executable_target(value))
            {
                let display = Path::new(&subkey)
                    .file_stem()
                    .and_then(OsStr::to_str)
                    .unwrap_or(&subkey)
                    .to_owned();
                result.push(executable_app(display, target));
            }
        }
        index += 1;
    }
    let _ = unsafe { RegCloseKey(key) };
}

fn registry_default_string(root: HKEY, subkey: &str) -> Option<String> {
    let subkey = wide(subkey);
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status != ERROR_SUCCESS || bytes < 2 {
        return None;
    }
    let mut buffer = vec![0u16; bytes as usize / 2];
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let length = buffer
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

fn packaged_apps() -> Vec<InstalledApp> {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let should_uninitialize = initialized.is_ok();
    let result = (|| -> windows::core::Result<Vec<InstalledApp>> {
        let manager = PackageManager::new()?;
        let sid = HSTRING::from(crate::session::current_session_identity()?.user_sid);
        let packages = manager.FindPackagesByUserSecurityId(&sid)?;
        let iterator = packages.First()?;
        let mut result = Vec::new();
        while iterator.HasCurrent()? {
            let package = iterator.Current()?;
            if let Ok(entries) = package
                .GetAppListEntriesAsync()
                .and_then(|value| value.get())
            {
                for index in 0..entries.Size()? {
                    let entry = entries.GetAt(index)?;
                    let aumid = entry.AppUserModelId()?.to_string();
                    let name = entry.DisplayInfo()?.DisplayName()?.to_string();
                    if !aumid.is_empty() && !name.is_empty() {
                        result.push(InstalledApp {
                            canonical_id: format!("aumid:{aumid}"),
                            name,
                            target: aumid,
                            kind: AppLaunchKind::Aumid,
                        });
                    }
                }
            }
            if !iterator.MoveNext()? {
                break;
            }
        }
        Ok(result)
    })()
    .unwrap_or_default();
    if should_uninitialize {
        unsafe { RoUninitialize() };
    }
    result
}

fn executable_app(name: String, target: String) -> InstalledApp {
    let target = normalize_windows_path(
        fs::canonicalize(&target).unwrap_or_else(|_| PathBuf::from(&target)),
    )
    .display()
    .to_string();
    InstalledApp {
        canonical_id: format!("exe:{target}"),
        name,
        target,
        kind: AppLaunchKind::Executable,
    }
}

fn normalize_windows_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

fn executable_target(value: &str) -> bool {
    let path = Path::new(value);
    path.is_absolute()
        && path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|value| value.eq_ignore_ascii_case("exe"))
}

fn executable_name(value: &str) -> &str {
    Path::new(value)
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or(value)
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{executable_app, executable_target, normalize_windows_path, AppLaunchKind};

    #[test]
    fn executable_ids_are_canonical_and_shell_free() {
        let app = executable_app("Editor".into(), r"C:\Tools\Editor.exe".into());
        assert_eq!(app.kind, AppLaunchKind::Executable);
        assert!(app.canonical_id.starts_with("exe:"));
        assert!(executable_target(&app.target));
        assert!(!executable_target("cmd /c editor.exe"));
        assert_eq!(
            normalize_windows_path(PathBuf::from(r"\\?\C:\Tools\Editor.exe")),
            PathBuf::from(r"C:\Tools\Editor.exe")
        );
    }
}
