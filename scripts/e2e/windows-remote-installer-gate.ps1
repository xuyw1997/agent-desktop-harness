[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][uri]$InstallerUrl,
    [Parameter(Mandatory = $true)][ValidatePattern("^[0-9A-Fa-f]{64}$")][string]$InstallerSha256,
    [string]$GateRoot = "C:\ADH-Remote-Installer-Gate",
    [ValidateSet("codex", "claude")][string]$AgentClient
)

$ErrorActionPreference = "Stop"
if ([Environment]::OSVersion.Version.Build -lt 26100) { throw "Windows build 26100 or newer is required" }
if ((Get-Culture).Name -ne "en-US") { throw "clean VM locale must be en-US" }
if ((Get-Command rustc.exe -ErrorAction SilentlyContinue) -or (Get-Command python.exe -ErrorAction SilentlyContinue)) {
    throw "remote clean VM must not expose Rust or system Python on PATH"
}
if (Test-Path -LiteralPath $GateRoot) { Remove-Item -LiteralPath $GateRoot -Recurse -Force }
New-Item -ItemType Directory -Force -Path $GateRoot | Out-Null
$Installer = Join-Path $GateRoot "adh-installer.exe"
$DataRoot = Join-Path $GateRoot "data"
$env:ADH_DATA_ROOT = $DataRoot

Invoke-WebRequest -Uri $InstallerUrl -OutFile $Installer -UseBasicParsing
$ActualSha256 = (Get-FileHash -LiteralPath $Installer -Algorithm SHA256).Hash
if ($ActualSha256 -ne $InstallerSha256.ToUpperInvariant()) {
    throw "remote installer checksum mismatch: expected=$InstallerSha256 actual=$ActualSha256"
}

& $Installer install --silent | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer failed" }
$InstallRoot = Join-Path $env:LOCALAPPDATA "Programs\ADH"
$Adh = Join-Path $InstallRoot "payload\adh.exe"
$Uninstaller = Join-Path $InstallRoot "adh-uninstall.exe"
if (-not (Test-Path -LiteralPath $Adh) -or -not (Test-Path -LiteralPath $Uninstaller)) {
    throw "remote installer did not create the expected per-user layout"
}
& $Adh start | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer could not start ADH" }
$Doctor = (& $Adh doctor --json | Out-String) | ConvertFrom-Json
if (-not $Doctor.ready -or $Doctor.install.install_channel -ne "windows_installer") {
    throw "remote installer Doctor gate failed"
}
& $Adh python --code "print('remote installer ok')" | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer embedded Python gate failed" }
& $Adh dev smoke run --tier S0 --platform windows | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer S0 smoke failed" }
& $Adh dev smoke run --tier S1 --platform windows | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer S1 smoke failed" }
if ($AgentClient) {
    & $Adh install agent --client $AgentClient --scope user | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "remote installer agent integration failed for $AgentClient" }
}
& $Adh stop | Out-Null
& $Uninstaller uninstall --silent | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer uninstall failed" }
$Deadline = [DateTime]::UtcNow.AddSeconds(15)
while ((Test-Path -LiteralPath $InstallRoot) -and [DateTime]::UtcNow -lt $Deadline) {
    Start-Sleep -Milliseconds 100
}
if (Test-Path -LiteralPath $InstallRoot) { throw "remote installer root remained after uninstall" }
if (-not (Test-Path -LiteralPath $DataRoot)) { throw "remote installer removed ADH_DATA_ROOT" }

[ordered]@{
    ok = $true
    installer_url = $InstallerUrl.AbsoluteUri
    installer_sha256 = $ActualSha256
    install_channel = $Doctor.install.install_channel
    agent_client = $AgentClient
    data_root_preserved = $true
} | ConvertTo-Json
