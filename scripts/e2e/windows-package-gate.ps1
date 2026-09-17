[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$ZipPath,
    [Parameter(Mandatory = $true)][string]$TgzPath,
    [Parameter(Mandatory = $true)][string]$InstallerPath,
    [string]$GateRoot = "C:\ADH-Stage7-Gate"
)

$ErrorActionPreference = "Stop"
if ([Environment]::OSVersion.Version.Build -lt 26100) { throw "Windows build 26100 or newer is required" }
if ((Get-Culture).Name -ne "en-US") { throw "clean VM locale must be en-US" }
$SystemPythonCommands = @(
    Get-Command python.exe -All -ErrorAction SilentlyContinue |
        Where-Object { $_.Source -notlike "*\Microsoft\WindowsApps\python*.exe" }
)
if ((Get-Command rustc.exe -ErrorAction SilentlyContinue) -or $SystemPythonCommands.Count -gt 0) {
    throw "clean VM must not expose Rust or system Python on PATH"
}
if (Test-Path -LiteralPath $GateRoot) { Remove-Item -LiteralPath $GateRoot -Recurse -Force }
New-Item -ItemType Directory -Force -Path $GateRoot | Out-Null
$DataRoot = Join-Path $GateRoot "data"
$env:ADH_DATA_ROOT = $DataRoot

function Get-TreeDigest([string]$Root) {
    $lines = Get-ChildItem -LiteralPath $Root -Recurse -File | Sort-Object FullName | ForEach-Object {
        $relative = $_.FullName.Substring($Root.Length).TrimStart('\')
        "$relative`t$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash)"
    }
    $temp = Join-Path $env:TEMP "adh-stage7-tree-digest.txt"
    $lines | Set-Content -LiteralPath $temp -Encoding utf8
    (Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash
}

$ZipRoot = Join-Path $GateRoot "zip"
New-Item -ItemType Directory -Force -Path $ZipRoot | Out-Null
Expand-Archive -LiteralPath $ZipPath -DestinationPath $ZipRoot
$Payload = Get-ChildItem -LiteralPath $ZipRoot -Directory | Select-Object -First 1 -ExpandProperty FullName
$Adh = Join-Path $Payload "adh.exe"
$Before = Get-TreeDigest $Payload
& $Adh start | Out-Null
$Doctor = (& $Adh doctor --json | Out-String) | ConvertFrom-Json
if (-not $Doctor.ready -or $Doctor.mode -ne "release" -or $Doctor.install.install_channel -ne "windows_zip") { throw "ZIP Doctor gate failed" }
& $Adh run_python --file (Join-Path $PSScriptRoot "..\..\tests\contract\windows_first_usable\packaged_conformance.py") | Out-Null
if ($LASTEXITCODE -ne 0) { throw "packaged first-usable conformance failed" }
$SmokeScript = Join-Path $PSScriptRoot "..\windows\smoke.ps1"
& $SmokeScript -AdhPath $Adh run --tier S0 --platform windows | Out-Null
if ($LASTEXITCODE -ne 0) { throw "packaged S0 smoke failed" }
& $SmokeScript -AdhPath $Adh run --tier S1 --platform windows | Out-Null
if ($LASTEXITCODE -ne 0) { throw "packaged S1 smoke failed" }
& $Adh stop | Out-Null
if ((Get-TreeDigest $Payload) -ne $Before) { throw "ZIP install root changed while running" }
Remove-Item -LiteralPath $ZipRoot -Recurse -Force

& $InstallerPath install --silent | Out-Null
if ($LASTEXITCODE -ne 0) { throw "native installer failed" }
$InstalledRoot = Join-Path $env:LOCALAPPDATA "Programs\ADH"
$InstalledPayload = Join-Path $InstalledRoot "payload"
$InstalledAdh = Join-Path $InstalledPayload "adh.exe"
$Uninstaller = Join-Path $InstalledRoot "adh-uninstall.exe"
if (-not (Test-Path -LiteralPath $InstalledAdh) -or -not (Test-Path -LiteralPath $Uninstaller)) {
    throw "native installer did not create the expected per-user layout"
}
$InstalledBefore = Get-TreeDigest $InstalledPayload
& $InstalledAdh start | Out-Null
if ($LASTEXITCODE -ne 0) { throw "native installer could not start ADH" }
$InstallerDoctor = (& $InstalledAdh doctor --json | Out-String) | ConvertFrom-Json
if (-not $InstallerDoctor.ready -or $InstallerDoctor.install.install_channel -ne "windows_installer") {
    throw "native installer Doctor gate failed"
}
& $InstallerPath install --silent | Out-Null
if ($LASTEXITCODE -eq 0) { throw "native installer unexpectedly upgraded while ADH was running" }
& $Uninstaller uninstall --silent | Out-Null
if ($LASTEXITCODE -eq 0) { throw "native uninstaller unexpectedly removed ADH while it was running" }
& $InstalledAdh stop | Out-Null
& $InstallerPath install --silent | Out-Null
if ($LASTEXITCODE -ne 0) { throw "native installer idempotent upgrade failed" }
if ((Get-TreeDigest $InstalledPayload) -ne $InstalledBefore) { throw "native installer payload changed across idempotent upgrade" }
& $Uninstaller uninstall --silent | Out-Null
if ($LASTEXITCODE -ne 0) { throw "native uninstaller failed after ADH stopped" }
$UninstallWaitAttempts = 700
for ($Attempt = 0; (Test-Path -LiteralPath $InstalledRoot) -and $Attempt -lt $UninstallWaitAttempts; $Attempt++) {
    Start-Sleep -Milliseconds 100
}
if (Test-Path -LiteralPath $InstalledRoot) {
    $Residue = @(
        Get-ChildItem -LiteralPath $InstalledRoot -Force -Recurse -ErrorAction SilentlyContinue |
            ForEach-Object { $_.FullName.Substring($InstalledRoot.Length).TrimStart('\') }
    ) -join ", "
    throw "native installer root remained after uninstall; residue=$Residue"
}
if (-not (Test-Path -LiteralPath $DataRoot)) { throw "native uninstaller removed ADH_DATA_ROOT" }

$Prefix = Join-Path $GateRoot "npm-prefix"
$Cache = Join-Path $GateRoot "npm-cache"
& npm.cmd install --global --prefix $Prefix --cache $Cache $TgzPath
if ($LASTEXITCODE -ne 0) { throw "npm global install failed" }
$Shim = Join-Path $Prefix "adh.cmd"
Push-Location (Join-Path $env:WINDIR "Temp")
try {
    $NpmDoctor = (& $Shim doctor --json | Out-String) | ConvertFrom-Json
    if ($NpmDoctor.install.install_channel -ne "windows_npm") { throw "npm install channel mismatch" }
    & $Shim start | Out-Null
    & npm.cmd uninstall --global --prefix $Prefix --cache $Cache "@xuyuanwu/adh"
    if ($LASTEXITCODE -eq 0) { throw "npm uninstall unexpectedly succeeded while ADH was running" }
    & $Shim stop | Out-Null
} finally {
    Pop-Location
}
& npm.cmd uninstall --global --prefix $Prefix --cache $Cache "@xuyuanwu/adh"
if ($LASTEXITCODE -ne 0) { throw "npm uninstall failed after ADH stopped" }
if (Test-Path -LiteralPath $Shim) { throw "npm shim remained after uninstall" }
if (Test-Path -LiteralPath (Join-Path $Prefix "node_modules\@xuyuanwu\adh")) { throw "npm package remained after uninstall" }
if (-not (Test-Path -LiteralPath $DataRoot)) { throw "npm uninstall removed ADH_DATA_ROOT" }

[ordered]@{ ok = $true; zip = $ZipPath; installer = $InstallerPath; tgz = $TgzPath; data_root_preserved = $true } | ConvertTo-Json
