[CmdletBinding()]
param(
    [switch]$Online,
    [switch]$SkipBuild,
    [switch]$RegisterAgent
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$ProductRoot = Join-Path $env:LOCALAPPDATA "Programs\ADH"
$InstallRoot = Join-Path $ProductRoot "payload"
$PayloadRoot = Join-Path $RepoRoot "dist\release\windows\x64"
$Staging = Join-Path $ProductRoot ("payload.staging-{0}" -f $PID)
$Backup = Join-Path $ProductRoot ("payload.backup-{0}" -f $PID)
$LogRoot = Join-Path $RepoRoot ".adh-work\logs"
$LogPath = Join-Path $LogRoot "refresh.log"
$BuildStdoutPath = Join-Path $LogRoot "refresh-build.stdout.log"
$BuildStderrPath = Join-Path $LogRoot "refresh-build.stderr.log"
$BackupCleanupDeferred = $false

function Assert-ProductChild([string]$Path) {
    $ResolvedProductRoot = (Resolve-Path -LiteralPath $ProductRoot).Path
    $ResolvedParent = (Resolve-Path -LiteralPath (Split-Path -Parent $Path)).Path
    $Resolved = Join-Path $ResolvedParent (Split-Path -Leaf $Path)
    if ($ResolvedParent -ne $ResolvedProductRoot) {
        throw "refusing to modify a path outside the ADH product root: $Resolved"
    }
}

New-Item -ItemType Directory -Force -Path $LogRoot | Out-Null
Set-Content -LiteralPath $LogPath -Value ("ADH refresh {0}" -f (Get-Date -Format o))
if (-not $SkipBuild) {
    foreach ($BuildLog in @($BuildStdoutPath, $BuildStderrPath)) {
        if (Test-Path -LiteralPath $BuildLog) { Remove-Item -LiteralPath $BuildLog -Force }
    }
    $BuildArguments = @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", (Join-Path $PSScriptRoot "build.ps1")
    )
    if ($Online) { $BuildArguments += "-Online" }
    $BuildProcess = Start-Process -FilePath "powershell.exe" -ArgumentList $BuildArguments `
        -NoNewWindow -Wait -PassThru `
        -RedirectStandardOutput $BuildStdoutPath -RedirectStandardError $BuildStderrPath
    $BuildExitCode = $BuildProcess.ExitCode
    foreach ($BuildLog in @($BuildStdoutPath, $BuildStderrPath)) {
        if (Test-Path -LiteralPath $BuildLog) {
            Get-Content -LiteralPath $BuildLog | Add-Content -LiteralPath $LogPath
            Remove-Item -LiteralPath $BuildLog -Force
        }
    }
    if ($BuildExitCode -ne 0) { throw "ADH build/verify failed; see $LogPath" }
}
foreach ($Required in @("adh.exe", "adhd.exe", "adh-windows-driver.exe", "adh-python-worker.exe", "runtime-manifest.json", "payload-manifest.json")) {
    if (-not (Test-Path -LiteralPath (Join-Path $PayloadRoot $Required) -PathType Leaf)) {
        throw "verified payload is missing $Required`: $PayloadRoot"
    }
}

New-Item -ItemType Directory -Force -Path $ProductRoot | Out-Null
foreach ($Target in @($Staging, $Backup)) {
    Assert-ProductChild $Target
    if (Test-Path -LiteralPath $Target) { Remove-Item -LiteralPath $Target -Recurse -Force }
}
if (Test-Path -LiteralPath (Join-Path $InstallRoot "adh.exe") -PathType Leaf) {
    & (Join-Path $InstallRoot "adh.exe") stop | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "failed to stop the installed ADH runtime" }
}
Copy-Item -LiteralPath $PayloadRoot -Destination $Staging -Recurse

$HadPrevious = Test-Path -LiteralPath $InstallRoot
try {
    if ($HadPrevious) { Move-Item -LiteralPath $InstallRoot -Destination $Backup }
    Move-Item -LiteralPath $Staging -Destination $InstallRoot
    $Adh = Join-Path $InstallRoot "adh.exe"
    & $Adh start | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "the refreshed ADH daemon did not start" }
    $Doctor = (& $Adh doctor --json | Out-String) | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or -not $Doctor.ready -or $Doctor.mode -ne "release") {
        throw "the refreshed ADH runtime failed Doctor readiness"
    }
    if ($RegisterAgent) {
        & $Adh install agent --client codex --scope user
        if ($LASTEXITCODE -ne 0) { throw "ADH agent integration registration failed" }
    }
    if (Test-Path -LiteralPath $Backup) {
        try {
            Remove-Item -LiteralPath $Backup -Recurse -Force
        } catch {
            # Existing host-managed MCP processes may still be executing from
            # the renamed payload. The new payload is already installed and
            # verified, so cleanup must not turn a successful refresh into a
            # rollback or terminate other active agent tasks.
            $BackupCleanupDeferred = $true
            Add-Content -LiteralPath $LogPath -Value (
                "backup cleanup deferred for {0}: {1}" -f $Backup, $_.Exception.Message
            )
        }
    }
} catch {
    if (Test-Path -LiteralPath (Join-Path $InstallRoot "adh.exe") -PathType Leaf) {
        & (Join-Path $InstallRoot "adh.exe") stop | Out-Null
    }
    Assert-ProductChild $InstallRoot
    if (Test-Path -LiteralPath $InstallRoot) { Remove-Item -LiteralPath $InstallRoot -Recurse -Force }
    if ($HadPrevious -and (Test-Path -LiteralPath $Backup)) {
        Move-Item -LiteralPath $Backup -Destination $InstallRoot
        & (Join-Path $InstallRoot "adh.exe") start | Out-Null
    }
    throw
}

[ordered]@{
    ok = $true
    install_root = $InstallRoot
    payload_root = $PayloadRoot
    agent_registration_updated = [bool]$RegisterAgent
    backup_cleanup_deferred = $BackupCleanupDeferred
    backup_path = if ($BackupCleanupDeferred) { $Backup } else { $null }
    log = $LogPath
} | ConvertTo-Json
