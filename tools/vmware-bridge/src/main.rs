use std::env;
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::PCWSTR;
use windows::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    VIRTUAL_KEY, VK_CONTROL, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetForegroundWindow, GetWindowThreadProcessId,
    SetForegroundWindow, ShowWindow, SW_RESTORE,
};

const SNAPSHOT_NAME: &str = "clean-user-win11-logged-in";
const GUEST_CREDENTIAL_TARGET: &str = "ADH VMware Guest: Windows 11 x64";
const GITHUB_CREDENTIAL_TARGET: &str = "ADH GitHub: xuyw1997/agent-desktop-harness";
const VM_WINDOW_TITLE: &str = "Windows 11 x64 - VMware Workstation";
const GUEST_POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
const GUEST_BRIDGE_ROOT: &str = r"C:\Users\Public\Documents\ADH-VM-Bridge";
const GUEST_PRIVATE_GATE: &str =
    r"\\vmware-host\Shared Folders\adh-e2e\windows-private-release-gate.ps1";

#[derive(Debug)]
struct Config {
    repo_root: PathBuf,
    vmrun: PathBuf,
    vmx: PathBuf,
    vm_credential_target: String,
}

struct Secret(String);

impl Secret {
    fn expose(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // SAFETY: the bytes are overwritten only while the String is being dropped and
        // are never observed again as UTF-8.
        unsafe { self.0.as_bytes_mut().fill(0) };
    }
}

struct Credential {
    username: String,
    password: Secret,
}

struct CredentialGuard(*mut CREDENTIALW);

impl Drop for CredentialGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: CredReadW allocated this credential and ownership is released once.
            unsafe { CredFree(self.0.cast::<c_void>()) };
        }
    }
}

struct InputAttachment {
    current_thread: u32,
    foreground_thread: u32,
}

impl Drop for InputAttachment {
    fn drop(&mut self) {
        // SAFETY: this reverses the successful attachment created for the same
        // two thread identifiers in attach_to_foreground_input.
        unsafe {
            let _ = AttachThreadInput(self.current_thread, self.foreground_thread, false);
        }
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("vmware-bridge error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = Config::load()?;
    let mut arguments = env::args().skip(1);
    let command = arguments.next().unwrap_or_else(|| "help".to_owned());
    match command.as_str() {
        "check" => check_credentials(&config),
        "status" => status(&config),
        "start-clean" => start_clean(&config),
        "start-current" => start_current(&config),
        "stop" => stop_vm(&config),
        "login" => login(&config),
        "finish-reset" => finish_reset(&config),
        "private-release-gate" => {
            if arguments.next().is_some() {
                return Err("private-release-gate accepts no arguments".to_owned());
            }
            private_release_gate(&config)
        }
        "capture" => {
            let destination = arguments
                .next()
                .ok_or_else(|| "capture requires a repository-local output path".to_owned())?;
            if arguments.next().is_some() {
                return Err("capture accepts exactly one output path".to_owned());
            }
            capture_screen(&config, Path::new(&destination))
        }
        "exec" | "exec-interactive" => {
            let interactive = command == "exec-interactive";
            let script = arguments
                .next()
                .ok_or_else(|| "exec requires a repository-local .ps1 path".to_owned())?;
            if arguments.next().is_some() {
                return Err("exec accepts exactly one .ps1 path".to_owned());
            }
            exec_guest_script(&config, Path::new(&script), interactive)
        }
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        _ => Err(format!("unknown command: {command}")),
    }
}

impl Config {
    fn load() -> Result<Self, String> {
        let user_profile = env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .ok_or_else(|| "USERPROFILE is not set".to_owned())?;
        let program_files = env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .ok_or_else(|| "ProgramFiles is not set".to_owned())?;
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .canonicalize()
            .map_err(|error| format!("resolve repository root: {error}"))?;
        let vmx = user_profile
            .join("Documents")
            .join("Virtual Machines")
            .join("Windows 11 x64")
            .join("Windows 11 x64.vmx");
        let vmrun = program_files
            .join("VMware")
            .join("VMware Workstation")
            .join("vmrun.exe");
        if !vmx.is_file() {
            return Err(format!("VM configuration not found: {}", vmx.display()));
        }
        if !vmrun.is_file() {
            return Err(format!("vmrun.exe not found: {}", vmrun.display()));
        }
        let vm_credential_target = format!("VMware Encrypted VM: {}", vmx.display());
        Ok(Self {
            repo_root,
            vmrun,
            vmx,
            vm_credential_target,
        })
    }
}

fn print_help() {
    println!("adh-vmware-bridge check");
    println!("adh-vmware-bridge status");
    println!("adh-vmware-bridge start-clean");
    println!("adh-vmware-bridge start-current");
    println!("adh-vmware-bridge stop");
    println!("adh-vmware-bridge login");
    println!("adh-vmware-bridge finish-reset");
    println!("adh-vmware-bridge private-release-gate");
    println!("adh-vmware-bridge capture <repository-local-output>");
    println!("adh-vmware-bridge exec <repository-local.ps1>");
    println!("adh-vmware-bridge exec-interactive <repository-local.ps1>");
}

fn check_credentials(config: &Config) -> Result<(), String> {
    let _vm = read_credential(&config.vm_credential_target)?;
    let guest = read_guest_credential()?;
    if guest.username.trim().is_empty() {
        return Err("guest credential has an empty username".to_owned());
    }
    println!("credentials=ok");
    Ok(())
}

fn status(config: &Config) -> Result<(), String> {
    let vm = read_credential(&config.vm_credential_target)?;
    let snapshots = run_vmrun(config, &vm, None, "listSnapshots", &[])?;
    let running = run_vmrun_without_credentials(config, "list", &[])?;
    let tools = run_vmrun(config, &vm, None, "checkToolsState", &[])?;
    println!("vmx={}", config.vmx.display());
    println!("baseline={SNAPSHOT_NAME}");
    println!("snapshots={}", compact_output(&snapshots.stdout));
    println!(
        "running={}",
        output_contains_path(&running.stdout, &config.vmx)
    );
    println!("tools={}", compact_output(&tools.stdout));
    Ok(())
}

fn start_clean(config: &Config) -> Result<(), String> {
    let vm = read_credential(&config.vm_credential_target)?;
    ensure_snapshot(config, &vm)?;
    if is_running(config)? {
        run_vmrun(config, &vm, None, "stop", &["hard"])?;
    }
    run_vmrun(config, &vm, None, "revertToSnapshot", &[SNAPSHOT_NAME])?;
    if !is_running(config)? {
        run_vmrun(config, &vm, None, "start", &["gui"])?;
    }
    wait_for_tools(config, &vm, 90)?;
    println!("start-clean=ok");
    Ok(())
}

fn start_current(config: &Config) -> Result<(), String> {
    let vm = read_credential(&config.vm_credential_target)?;
    if is_running(config)? {
        println!("start-current=already-running");
        return Ok(());
    }
    run_vmrun(config, &vm, None, "start", &["gui"])?;
    wait_for_tools(config, &vm, 90)?;
    println!("start-current=ok");
    Ok(())
}

fn private_release_gate(config: &Config) -> Result<(), String> {
    let github = read_credential(GITHUB_CREDENTIAL_TARGET)?;
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("system clock error: {error}"))?
            .as_millis()
    );
    let guest_private_key = format!(r"{GUEST_BRIDGE_ROOT}\private-gate-key-{nonce}.bin");
    let key_source = r#"
$keyPath = '__KEY_PATH__'
$rsa = New-Object System.Security.Cryptography.RSACryptoServiceProvider(2048)
$rsa.PersistKeyInCsp = $false
$privateBytes = $null
$protectedBytes = $null
try {
    $publicXml = $rsa.ToXmlString($false)
    $privateXml = $rsa.ToXmlString($true)
    $privateBytes = [Text.Encoding]::Unicode.GetBytes($privateXml)
    $protectedBytes = [Security.Cryptography.ProtectedData]::Protect(
        $privateBytes,
        $null,
        [Security.Cryptography.DataProtectionScope]::CurrentUser
    )
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $keyPath) | Out-Null
    [IO.File]::WriteAllBytes($keyPath, $protectedBytes)
    [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($publicXml))
} finally {
    if ($privateBytes) { [Array]::Clear($privateBytes, 0, $privateBytes.Length) }
    if ($protectedBytes) { [Array]::Clear($protectedBytes, 0, $protectedBytes.Length) }
    $privateXml = $null
    $rsa.Clear()
}
"#
    .replace(
        "__KEY_PATH__",
        &powershell_single_quoted(&guest_private_key),
    );

    let public_key = exec_guest_source(config, &key_source, true, Duration::from_secs(60))?;
    let public_key = public_key.trim();
    if public_key.is_empty()
        || !public_key
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'+' | b'/' | b'='))
    {
        cleanup_guest_file(config, &guest_private_key);
        return Err("guest returned an invalid ephemeral public key".to_owned());
    }

    let result = (|| {
        let ciphertext = encrypt_secret_for_guest(&github.password, public_key)?;
        let gate_source = r#"
$keyPath = '__KEY_PATH__'
$ciphertext = '__CIPHERTEXT__'
$gate = '__GATE_PATH__'
$protectedBytes = $null
$privateBytes = $null
$cipherBytes = $null
$tokenBytes = $null
$rsa = $null
try {
    $protectedBytes = [IO.File]::ReadAllBytes($keyPath)
    $privateBytes = [Security.Cryptography.ProtectedData]::Unprotect(
        $protectedBytes,
        $null,
        [Security.Cryptography.DataProtectionScope]::CurrentUser
    )
    $privateXml = [Text.Encoding]::Unicode.GetString($privateBytes)
    $rsa = New-Object System.Security.Cryptography.RSACryptoServiceProvider
    $rsa.PersistKeyInCsp = $false
    $rsa.FromXmlString($privateXml)
    $cipherBytes = [Convert]::FromBase64String($ciphertext)
    $tokenBytes = $rsa.Decrypt($cipherBytes, $true)
    $token = [Text.Encoding]::UTF8.GetString($tokenBytes)
    $env:ADH_GITHUB_TOKEN = $token
    & $gate -NonInteractive
    if (-not $?) { throw 'private release gate failed' }
    $global:LASTEXITCODE = 0
} finally {
    Remove-Item Env:ADH_GITHUB_TOKEN -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $keyPath -Force -ErrorAction SilentlyContinue
    foreach ($buffer in @($protectedBytes, $privateBytes, $cipherBytes, $tokenBytes)) {
        if ($buffer) { [Array]::Clear($buffer, 0, $buffer.Length) }
    }
    $token = $null
    $privateXml = $null
    if ($rsa) { $rsa.Clear() }
}
"#
        .replace(
            "__KEY_PATH__",
            &powershell_single_quoted(&guest_private_key),
        )
        .replace("__CIPHERTEXT__", &powershell_single_quoted(&ciphertext))
        .replace(
            "__GATE_PATH__",
            &powershell_single_quoted(GUEST_PRIVATE_GATE),
        );
        let output = exec_guest_source(config, &gate_source, true, Duration::from_secs(900))?;
        print_guest_output(&output);
        Ok(())
    })();
    cleanup_guest_file(config, &guest_private_key);
    result
}

fn encrypt_secret_for_guest(secret: &Secret, public_key: &str) -> Result<String, String> {
    let source = r#"
$rsa = New-Object System.Security.Cryptography.RSACryptoServiceProvider
$rsa.PersistKeyInCsp = $false
$plainBytes = $null
$cipherBytes = $null
try {
    $publicXmlBytes = [Convert]::FromBase64String($env:ADH_VM_PRIVATE_GATE_PUBLIC_KEY)
    $publicXml = [Text.Encoding]::Unicode.GetString($publicXmlBytes)
    $rsa.FromXmlString($publicXml)
    $plainBytes = [Text.Encoding]::UTF8.GetBytes($env:ADH_VM_PRIVATE_GATE_TOKEN)
    $cipherBytes = $rsa.Encrypt($plainBytes, $true)
    [Convert]::ToBase64String($cipherBytes)
} finally {
    Remove-Item Env:ADH_VM_PRIVATE_GATE_TOKEN -ErrorAction SilentlyContinue
    Remove-Item Env:ADH_VM_PRIVATE_GATE_PUBLIC_KEY -ErrorAction SilentlyContinue
    if ($plainBytes) { [Array]::Clear($plainBytes, 0, $plainBytes.Length) }
    if ($cipherBytes) { [Array]::Clear($cipherBytes, 0, $cipherBytes.Length) }
    $publicXml = $null
    $rsa.Clear()
}
"#;
    let encoded = powershell_encoded_command(source);
    let mut process = Command::new("powershell.exe");
    process.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
        encoded.as_str(),
    ]);
    process.env("ADH_VM_PRIVATE_GATE_TOKEN", secret.expose());
    process.env("ADH_VM_PRIVATE_GATE_PUBLIC_KEY", public_key);
    let output = run_process(process, &[secret.expose()], Duration::from_secs(30))?;
    let ciphertext = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if ciphertext.is_empty()
        || !ciphertext
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'+' | b'/' | b'='))
    {
        return Err("host encryption returned an invalid ciphertext".to_owned());
    }
    Ok(ciphertext)
}

fn cleanup_guest_file(config: &Config, guest_path: &str) {
    if let (Ok(vm), Ok(guest)) = (
        read_credential(&config.vm_credential_target),
        read_guest_credential(),
    ) {
        let _ = run_vmrun(
            config,
            &vm,
            Some(&guest),
            "deleteFileInGuest",
            &[guest_path],
        );
    }
}

fn powershell_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

fn stop_vm(config: &Config) -> Result<(), String> {
    let vm = read_credential(&config.vm_credential_target)?;
    if !is_running(config)? {
        println!("stop=already-stopped");
        return Ok(());
    }
    run_vmrun(config, &vm, None, "stop", &["soft"])?;
    let started = Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(60) {
        if !is_running(config)? {
            println!("stop=ok");
            return Ok(());
        }
        thread::sleep(std::time::Duration::from_secs(1));
    }
    Err("VM did not stop within 60 seconds".to_owned())
}

fn login(config: &Config) -> Result<(), String> {
    let vm = read_credential(&config.vm_credential_target)?;
    let guest = read_guest_credential()?;
    if !is_running(config)? {
        return Err("VM is not running; use start-clean first".to_owned());
    }
    wait_for_tools(config, &vm, 90)?;
    if has_interactive_session(config, &vm, &guest)? {
        println!("login=already-interactive");
        return Ok(());
    }

    // Dismiss the Windows lock-screen cover, then deliver the secret only
    // after the exact fixed VM window is verified as foreground.
    grab_vm_keyboard()?;
    send_enter_to_vm_window()?;
    thread::sleep(std::time::Duration::from_secs(2));
    send_secret_and_enter_to_vm_window(&guest.password)?;

    let login_started = Instant::now();
    while login_started.elapsed() < std::time::Duration::from_secs(45) {
        if has_interactive_session(config, &vm, &guest)? {
            println!("login=ok");
            return Ok(());
        }
        thread::sleep(std::time::Duration::from_secs(2));
    }
    Err("guest login did not produce an interactive desktop within 45 seconds".to_owned())
}

fn finish_reset(config: &Config) -> Result<(), String> {
    let vm = read_credential(&config.vm_credential_target)?;
    ensure_snapshot(config, &vm)?;
    if is_running(config)? {
        run_vmrun(config, &vm, None, "stop", &["hard"])?;
    }
    run_vmrun(config, &vm, None, "revertToSnapshot", &[SNAPSHOT_NAME])?;
    if is_running(config)? {
        run_vmrun(config, &vm, None, "stop", &["hard"])?;
    }
    println!("finish-reset=ok");
    Ok(())
}

fn capture_screen(config: &Config, destination: &Path) -> Result<(), String> {
    let destination = if destination.is_absolute() {
        destination.to_path_buf()
    } else {
        config.repo_root.join(destination)
    };
    let parent = destination
        .parent()
        .ok_or_else(|| "capture destination has no parent directory".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create capture directory {}: {error}", parent.display()))?;
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("resolve capture directory: {error}"))?;
    if !parent.starts_with(&config.repo_root) {
        return Err("capture destination must stay inside the repository".to_owned());
    }
    let destination = parent.join(
        destination
            .file_name()
            .ok_or_else(|| "capture destination has no file name".to_owned())?,
    );
    let destination_text = path_text(&destination)?;
    let vm = read_credential(&config.vm_credential_target)?;
    let guest = read_guest_credential()?;
    run_vmrun(
        config,
        &vm,
        Some(&guest),
        "captureScreen",
        &[destination_text.as_str()],
    )?;
    println!("capture={}", destination.display());
    Ok(())
}

fn exec_guest_script(config: &Config, script: &Path, interactive: bool) -> Result<(), String> {
    let script = script
        .canonicalize()
        .map_err(|error| format!("resolve script path: {error}"))?;
    if !script.starts_with(&config.repo_root) {
        return Err("exec script must stay inside the repository".to_owned());
    }
    if script.extension().and_then(|value| value.to_str()) != Some("ps1") {
        return Err("exec script must use the .ps1 extension".to_owned());
    }
    let source = fs::read_to_string(&script)
        .map_err(|error| format!("read guest script {}: {error}", script.display()))?;
    let output = exec_guest_source(config, &source, interactive, Duration::from_secs(120))?;
    print_guest_output(&output);
    Ok(())
}

fn exec_guest_source(
    config: &Config,
    source: &str,
    interactive: bool,
    command_timeout: Duration,
) -> Result<String, String> {
    let vm = read_credential(&config.vm_credential_target)?;
    let guest = read_guest_credential()?;
    if !is_running(config)? {
        return Err("VM is not running; use start-clean first".to_owned());
    }
    wait_for_tools(config, &vm, 90)?;

    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("system clock error: {error}"))?
            .as_millis()
    );
    let guest_output = format!(r"{GUEST_BRIDGE_ROOT}\output-{nonce}.txt");
    let guest_exit = format!(r"{GUEST_BRIDGE_ROOT}\exit-{nonce}.txt");
    let wrapper = powershell_wrapper(&source, &guest_output, &guest_exit);
    let encoded = powershell_encoded_command(&wrapper);

    let mut run_arguments = Vec::new();
    if interactive {
        run_arguments.push("-interactive".to_owned());
    }
    run_arguments.extend([
        GUEST_POWERSHELL.to_owned(),
        "-NoProfile".to_owned(),
        "-ExecutionPolicy".to_owned(),
        "Bypass".to_owned(),
        "-EncodedCommand".to_owned(),
        encoded,
    ]);
    let run_refs = run_arguments.iter().map(String::as_str).collect::<Vec<_>>();
    run_vmrun_with_timeout(
        config,
        &vm,
        Some(&guest),
        "runProgramInGuest",
        &run_refs,
        command_timeout,
    )?;

    let host_output = env::temp_dir().join(format!("adh-vm-bridge-output-{nonce}.txt"));
    let host_exit = env::temp_dir().join(format!("adh-vm-bridge-exit-{nonce}.txt"));
    let host_output_text = path_text(&host_output)?;
    copy_file_from_guest_with_retry(
        config,
        &vm,
        &guest,
        guest_output.as_str(),
        host_output_text.as_str(),
    )?;
    let host_exit_text = path_text(&host_exit)?;
    copy_file_from_guest_with_retry(
        config,
        &vm,
        &guest,
        guest_exit.as_str(),
        host_exit_text.as_str(),
    )?;

    let output_text =
        fs::read_to_string(&host_output).map_err(|error| format!("read guest output: {error}"))?;
    let exit_text =
        fs::read_to_string(&host_exit).map_err(|error| format!("read guest exit code: {error}"))?;
    let _ = fs::remove_file(&host_output);
    let _ = fs::remove_file(&host_exit);
    let _ = run_vmrun(
        config,
        &vm,
        Some(&guest),
        "deleteFileInGuest",
        &[guest_output.as_str()],
    );
    let _ = run_vmrun(
        config,
        &vm,
        Some(&guest),
        "deleteFileInGuest",
        &[guest_exit.as_str()],
    );

    let exit_code = exit_text.trim_start_matches('\u{feff}').trim();
    if exit_code != "0" {
        return Err(format!("guest PowerShell exited with code {exit_code}"));
    }
    Ok(output_text.trim_start_matches('\u{feff}').to_owned())
}

fn print_guest_output(output: &str) {
    print!("{output}");
    if !output.ends_with(['\r', '\n']) {
        println!();
    }
}

fn powershell_wrapper(source: &str, output: &str, exit_file: &str) -> String {
    let escaped_output = output.replace('\'', "''");
    let escaped_exit = exit_file.replace('\'', "''");
    format!(
        r#"$bridgeOutput = '{escaped_output}'
$bridgeExit = '{escaped_exit}'
$bridgeCode = 0
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $bridgeOutput) | Out-Null
try {{
    & {{
{source}
    }} *>&1 | Out-File -LiteralPath $bridgeOutput -Encoding utf8
    if ($LASTEXITCODE -is [int]) {{ $bridgeCode = $LASTEXITCODE }}
    elseif (-not $?) {{ $bridgeCode = 1 }}
}} catch {{
    $_ | Out-String | Out-File -LiteralPath $bridgeOutput -Encoding utf8 -Append
    $bridgeCode = 1
}}
Set-Content -LiteralPath $bridgeExit -Value $bridgeCode -Encoding ascii
exit 0
"#
    )
}

fn powershell_encoded_command(script: &str) -> String {
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    base64_encode(&bytes)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(TABLE[(first >> 2) as usize] as char);
        output.push(TABLE[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            output.push(TABLE[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(TABLE[(third & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

fn ensure_snapshot(config: &Config, vm: &Credential) -> Result<(), String> {
    let snapshots = run_vmrun(config, vm, None, "listSnapshots", &[])?;
    let text = String::from_utf8_lossy(&snapshots.stdout);
    if !text.lines().any(|line| line.trim() == SNAPSHOT_NAME) {
        return Err(format!("baseline snapshot not found: {SNAPSHOT_NAME}"));
    }
    Ok(())
}

fn has_interactive_session(
    config: &Config,
    vm: &Credential,
    guest: &Credential,
) -> Result<bool, String> {
    let output = run_vmrun(config, vm, Some(guest), "listProcessesInGuest", &[])?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.to_ascii_lowercase().contains("explorer.exe")))
}

fn send_enter_to_vm_window() -> Result<(), String> {
    let inputs = [
        keyboard_input(VK_RETURN, 0, Default::default()),
        keyboard_input(VK_RETURN, 0, KEYEVENTF_KEYUP),
    ];
    send_keyboard_inputs_to_vm_window(&inputs)
}

fn grab_vm_keyboard() -> Result<(), String> {
    let letter_g = VIRTUAL_KEY(b'G' as u16);
    let inputs = [
        keyboard_input(VK_CONTROL, 0, Default::default()),
        keyboard_input(letter_g, 0, Default::default()),
        keyboard_input(letter_g, 0, KEYEVENTF_KEYUP),
        keyboard_input(VK_CONTROL, 0, KEYEVENTF_KEYUP),
    ];
    send_keyboard_inputs_to_vm_window(&inputs)
}

fn send_secret_and_enter_to_vm_window(secret: &Secret) -> Result<(), String> {
    let mut inputs = Vec::with_capacity(secret.0.encode_utf16().count() * 2 + 2);
    for unit in secret.0.encode_utf16() {
        inputs.push(keyboard_input(Default::default(), unit, KEYEVENTF_UNICODE));
        inputs.push(keyboard_input(
            Default::default(),
            unit,
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
        ));
    }
    inputs.push(keyboard_input(VK_RETURN, 0, Default::default()));
    inputs.push(keyboard_input(VK_RETURN, 0, KEYEVENTF_KEYUP));
    let result = send_keyboard_inputs_to_vm_window(&inputs);
    inputs.fill(INPUT::default());
    result
}

fn keyboard_input(
    virtual_key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY,
    scan_code: u16,
    flags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS,
) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: virtual_key,
                wScan: scan_code,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn send_keyboard_inputs_to_vm_window(inputs: &[INPUT]) -> Result<(), String> {
    let title = VM_WINDOW_TITLE
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    // SAFETY: title is a valid NUL-terminated UTF-16 string. The exact fixed
    // title prevents this bridge from directing input at an arbitrary window.
    let window = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) }
        .map_err(|_| format!("VMware window is unavailable: {VM_WINDOW_TITLE}"))?;
    // SAFETY: window was returned by FindWindowW. Thread identifiers are read
    // from live host windows and used only for this short focus operation.
    let attachment = unsafe {
        let foreground = GetForegroundWindow();
        let current_thread = GetCurrentThreadId();
        let foreground_thread = GetWindowThreadProcessId(foreground, None);
        if foreground == window {
            None
        } else if foreground_thread != 0 && foreground_thread != current_thread {
            if !AttachThreadInput(current_thread, foreground_thread, true).as_bool() {
                return Err("could not attach to the current foreground input queue".to_owned());
            }
            Some(InputAttachment {
                current_thread,
                foreground_thread,
            })
        } else {
            None
        }
    };

    // SAFETY: window remains valid for these immediate calls. ShowWindow's
    // previous visibility result is not an error.
    unsafe {
        let _ = ShowWindow(window, SW_RESTORE);
        BringWindowToTop(window)
            .map_err(|_| "Windows could not raise the fixed VMware VM window".to_owned())?;
        let _ = SetForegroundWindow(window);
    }
    thread::sleep(std::time::Duration::from_millis(250));
    // Keep the input queues attached until focus has settled, then restore the
    // host's normal thread isolation before emitting the key event.
    drop(attachment);
    // SAFETY: this only compares live opaque window handles.
    if unsafe { GetForegroundWindow() } != window {
        return Err("Windows refused to focus the fixed VMware VM window".to_owned());
    }
    // SAFETY: inputs contains initialized keyboard INPUT records for the
    // duration of SendInput.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        return Err(format!(
            "Windows injected only {sent} of {} Enter key events",
            inputs.len()
        ));
    }
    Ok(())
}

fn wait_for_tools(config: &Config, vm: &Credential, timeout_seconds: u64) -> Result<(), String> {
    let started = Instant::now();
    let timeout = std::time::Duration::from_secs(timeout_seconds);
    while started.elapsed() < timeout {
        if let Ok(output) = run_vmrun(config, vm, None, "checkToolsState", &[]) {
            if compact_output(&output.stdout).eq_ignore_ascii_case("running") {
                return Ok(());
            }
        }
        thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(format!(
        "VMware Tools did not become ready within {timeout_seconds} seconds"
    ))
}

fn is_running(config: &Config) -> Result<bool, String> {
    let output = run_vmrun_without_credentials(config, "list", &[])?;
    Ok(output_contains_path(&output.stdout, &config.vmx))
}

fn output_contains_path(output: &[u8], path: &Path) -> bool {
    let target = path.to_string_lossy();
    String::from_utf8_lossy(output)
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(&target))
}

fn compact_output(output: &[u8]) -> String {
    String::from_utf8_lossy(output)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn path_text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("path is not valid Unicode: {}", path.display()))
}

fn run_vmrun(
    config: &Config,
    vm: &Credential,
    guest: Option<&Credential>,
    command: &str,
    arguments: &[&str],
) -> Result<Output, String> {
    run_vmrun_with_timeout(
        config,
        vm,
        guest,
        command,
        arguments,
        Duration::from_secs(120),
    )
}

fn run_vmrun_with_timeout(
    config: &Config,
    vm: &Credential,
    guest: Option<&Credential>,
    command: &str,
    arguments: &[&str],
    timeout: Duration,
) -> Result<Output, String> {
    let mut process = Command::new(&config.vmrun);
    process.args(["-T", "ws", "-vp", vm.password.expose()]);
    if let Some(guest) = guest {
        process.args([
            "-gu",
            guest.username.as_str(),
            "-gp",
            guest.password.expose(),
        ]);
    }
    process.arg(command).arg(&config.vmx).args(arguments);
    run_process(
        process,
        &[
            vm.password.expose(),
            guest.map(|item| item.password.expose()).unwrap_or(""),
        ],
        timeout,
    )
}

fn copy_file_from_guest_with_retry(
    config: &Config,
    vm: &Credential,
    guest: &Credential,
    guest_path: &str,
    host_path: &str,
) -> Result<(), String> {
    let started = Instant::now();
    let timeout = std::time::Duration::from_secs(10);
    loop {
        match run_vmrun(
            config,
            vm,
            Some(guest),
            "CopyFileFromGuestToHost",
            &[guest_path, host_path],
        ) {
            Ok(_) => return Ok(()),
            Err(error)
                if started.elapsed() < timeout
                    && error.to_ascii_lowercase().contains("file was not found") =>
            {
                thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(error) => return Err(error),
        }
    }
}

fn run_vmrun_without_credentials(
    config: &Config,
    command: &str,
    arguments: &[&str],
) -> Result<Output, String> {
    let mut process = Command::new(&config.vmrun);
    process.args(["-T", "ws"]).arg(command).args(arguments);
    run_process(process, &[], Duration::from_secs(120))
}

fn run_process(
    mut command: Command,
    secrets: &[&str],
    timeout: Duration,
) -> Result<Output, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("start vmrun.exe: {error}"))?;
    let started = Instant::now();
    loop {
        match child
            .try_wait()
            .map_err(|error| format!("wait for vmrun.exe: {error}"))?
        {
            Some(_) => break,
            None if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "process exceeded the {}-second timeout",
                    timeout.as_secs()
                ));
            }
            None => thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("collect vmrun.exe output: {error}"))?;
    if output.status.success() {
        return Ok(output);
    }
    let mut message = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for secret in secrets.iter().copied().filter(|value| !value.is_empty()) {
        message = message.replace(secret, "<redacted>");
    }
    Err(format!("vmrun failed: {}", message.trim()))
}

fn read_credential(target: &str) -> Result<Credential, String> {
    let wide_target = target.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut pointer = std::ptr::null_mut::<CREDENTIALW>();
    // SAFETY: target is a valid NUL-terminated UTF-16 string and pointer receives
    // an allocation owned by CredFree.
    unsafe {
        CredReadW(
            PCWSTR(wide_target.as_ptr()),
            CRED_TYPE_GENERIC,
            0,
            &mut pointer,
        )
    }
    .map_err(|error| format!("credential is unavailable for the required target: {error}"))?;
    let guard = CredentialGuard(pointer);
    // SAFETY: CredReadW returned a valid CREDENTIALW for the lifetime of guard.
    let credential = unsafe { &*guard.0 };
    let username = if credential.UserName.is_null() {
        String::new()
    } else {
        // SAFETY: a non-null UserName is owned by the credential and NUL-terminated.
        unsafe { credential.UserName.to_string() }
            .map_err(|error| format!("decode credential username: {error}"))?
    };
    if credential.CredentialBlob.is_null() || credential.CredentialBlobSize == 0 {
        return Err("credential password is empty".to_owned());
    }
    // SAFETY: the non-null CredentialBlob points to CredentialBlobSize readable bytes.
    let mut blob = unsafe {
        std::slice::from_raw_parts(
            credential.CredentialBlob,
            credential.CredentialBlobSize as usize,
        )
        .to_vec()
    };
    let decoded = decode_credential_blob(&blob)?;
    blob.fill(0);
    if decoded.is_empty() {
        return Err("credential password is empty".to_owned());
    }
    Ok(Credential {
        username,
        password: Secret(decoded),
    })
}

fn read_guest_credential() -> Result<Credential, String> {
    read_credential(GUEST_CREDENTIAL_TARGET)
}

fn decode_credential_blob(blob: &[u8]) -> Result<String, String> {
    if blob.len() % 2 != 0 {
        return String::from_utf8(blob.to_vec())
            .map(|value| value.trim_end_matches('\0').to_owned())
            .map_err(|_| "credential blob is neither UTF-16LE nor UTF-8".to_owned());
    }
    let units = blob
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect::<Vec<_>>();
    String::from_utf16(&units)
        .map(|value| value.trim_end_matches('\0').to_owned())
        .map_err(|_| "credential blob is not valid UTF-16LE".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16_credential_blob() {
        let blob = "secret-密码"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(decode_credential_blob(&blob).unwrap(), "secret-密码");
    }

    #[test]
    fn base64_encoder_handles_padding() {
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
    }

    #[test]
    fn wrapper_does_not_embed_credentials() {
        let wrapper = powershell_wrapper("Write-Output 'ok'", r"C:\out.txt", r"C:\exit.txt");
        assert!(wrapper.contains("Write-Output 'ok'"));
        assert!(wrapper.contains("$bridgeCode"));
        assert!(!wrapper.contains(GUEST_CREDENTIAL_TARGET));
    }

    #[test]
    fn powershell_single_quote_escapes_values() {
        assert_eq!(powershell_single_quoted("a'b"), "a''b");
    }
}
