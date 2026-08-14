[CmdletBinding()]
param(
    [switch]$Online,
    [switch]$SkipBuild,
    [switch]$RegisterAgent,
    [switch]$SkipAgentRegistration
)

$ErrorActionPreference = "Stop"
if ($RegisterAgent -and $SkipAgentRegistration) {
    throw "-RegisterAgent and -SkipAgentRegistration cannot be used together"
}
$ShouldRegisterAgent = -not $SkipAgentRegistration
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
$InstalledRuntimeStopped = $false

function Assert-ProductChild([string]$Path) {
    $ResolvedProductRoot = (Resolve-Path -LiteralPath $ProductRoot).Path
    $ResolvedParent = (Resolve-Path -LiteralPath (Split-Path -Parent $Path)).Path
    $Resolved = Join-Path $ResolvedParent (Split-Path -Leaf $Path)
    if ($ResolvedParent -ne $ResolvedProductRoot) {
        throw "refusing to modify a path outside the ADH product root: $Resolved"
    }
}

function Start-RefreshStep([int]$Number, [int]$Total, [string]$Label) {
    $script:ActiveRefreshStep = $Number
    $script:ActiveRefreshLabel = $Label
    $script:ActiveRefreshStarted = Get-Date
    Write-Host -NoNewline "[$Number/$Total] $Label... "
    Add-Content -LiteralPath $script:RefreshLog -Value "`r`n[$Number/$Total] $Label"
}

function Complete-RefreshStep {
    $Elapsed = ((Get-Date) - $script:ActiveRefreshStarted).TotalSeconds
    Write-Host ("done ({0:N1}s)" -f $Elapsed)
    Add-Content -LiteralPath $script:RefreshLog -Value ("done ({0:N1}s)" -f $Elapsed)
    $script:ActiveRefreshStep = $null
    $script:ActiveRefreshLabel = $null
    $script:ActiveRefreshStarted = $null
}

function Skip-RefreshStep([int]$Number, [int]$Total, [string]$Label) {
    Write-Host "[$Number/$Total] $Label... skipped"
    Add-Content -LiteralPath $script:RefreshLog -Value "`r`n[$Number/$Total] $Label`r`nskipped"
}

function Fail-RefreshStep {
    if ($null -eq $script:ActiveRefreshStep) { return }
    $Elapsed = ((Get-Date) - $script:ActiveRefreshStarted).TotalSeconds
    Write-Host ("FAILED ({0:N1}s)" -f $Elapsed)
    Add-Content -LiteralPath $script:RefreshLog -Value ("FAILED ({0:N1}s)" -f $Elapsed)
}

function Show-RefreshFailureLog {
    if (Test-Path -LiteralPath $script:RefreshLog -PathType Leaf) {
        Write-Host "Last 40 log lines ($script:RefreshLog):"
        Get-Content -LiteralPath $script:RefreshLog -Tail 40 | Write-Host
    }
}

New-Item -ItemType Directory -Force -Path $LogRoot | Out-Null
$script:RefreshLog = $LogPath
Set-Content -LiteralPath $LogPath -Value ("ADH refresh {0}" -f (Get-Date -Format o))
$TotalSteps = 6
$Result = $null
$AgentRegistration = $null

try {
    if (-not $SkipBuild) {
        Start-RefreshStep 1 $TotalSteps "Build and verify release payload"
        # The static Doctor probe uses the session's canonical named pipe. Stop
        # an older installed daemon before verification so it cannot answer a
        # newer payload with a stale version/runtime identity.
        if (Test-Path -LiteralPath (Join-Path $InstallRoot "adh.exe") -PathType Leaf) {
            & (Join-Path $InstallRoot "adh.exe") stop | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "failed to stop the installed ADH runtime before payload verification" }
            $InstalledRuntimeStopped = $true
        }
        foreach ($BuildLog in @($BuildStdoutPath, $BuildStderrPath)) {
            if (Test-Path -LiteralPath $BuildLog) { Remove-Item -LiteralPath $BuildLog -Force }
        }
        $BuildArguments = @(
            "-NoProfile",
            "-ExecutionPolicy", "Bypass",
            "-File", (Join-Path $PSScriptRoot "build.ps1")
        )
        if ($Online) { $BuildArguments += "-Online" }
        # Invoke the build host directly so PowerShell waits only for that process
        # and exposes its real exit code. Start-Process -Wait can also wait for
        # long-lived MSVC telemetry descendants, while a Process object queried
        # after Wait-Process can report an unreliable exit code on Windows
        # PowerShell under ConstrainedLanguage.
        $PreviousErrorActionPreference = $ErrorActionPreference
        try {
            $ErrorActionPreference = "Continue"
            & powershell.exe @BuildArguments 1> $BuildStdoutPath 2> $BuildStderrPath
            $BuildExitCode = $LASTEXITCODE
        } finally {
            $ErrorActionPreference = $PreviousErrorActionPreference
        }
        foreach ($BuildLog in @($BuildStdoutPath, $BuildStderrPath)) {
            if (Test-Path -LiteralPath $BuildLog) {
                Get-Content -LiteralPath $BuildLog | Add-Content -LiteralPath $LogPath
                Remove-Item -LiteralPath $BuildLog -Force
            }
        }
        if ($BuildExitCode -ne 0) { throw "ADH build/verify failed; see $LogPath" }
        Complete-RefreshStep
    } else {
        Skip-RefreshStep 1 $TotalSteps "Build and verify release payload"
    }

    Start-RefreshStep 2 $TotalSteps "Validate release payload"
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
    Complete-RefreshStep

    Start-RefreshStep 3 $TotalSteps "Stop installed runtime and stage payload"
    if (Test-Path -LiteralPath (Join-Path $InstallRoot "adh.exe") -PathType Leaf) {
        & (Join-Path $InstallRoot "adh.exe") stop | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "failed to stop the installed ADH runtime" }
    }
    Copy-Item -LiteralPath $PayloadRoot -Destination $Staging -Recurse
    Complete-RefreshStep

    $HadPrevious = Test-Path -LiteralPath $InstallRoot
    try {
        Start-RefreshStep 4 $TotalSteps "Activate refreshed payload"
        if ($HadPrevious) { Move-Item -LiteralPath $InstallRoot -Destination $Backup }
        Move-Item -LiteralPath $Staging -Destination $InstallRoot
        Complete-RefreshStep

        Start-RefreshStep 5 $TotalSteps "Start, verify, and register refreshed runtime"
        $Adh = Join-Path $InstallRoot "adh.exe"
        & $Adh start | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "the refreshed ADH daemon did not start" }
        $Doctor = (& $Adh doctor --json | Out-String) | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or -not $Doctor.ready -or $Doctor.mode -ne "release") {
            throw "the refreshed ADH runtime failed Doctor readiness"
        }
        $PathRepair = (& $Adh windows repair-path --json | Out-String) | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or -not $PathRepair.ok) {
            throw "the refreshed ADH runtime failed user PATH repair"
        }
        if ($ShouldRegisterAgent) {
            $AgentRegistrationOutput = [string](& $Adh install agent --client codex --scope user | Out-String)
            $AgentRegistrationExitCode = $LASTEXITCODE
            Add-Content -LiteralPath $LogPath -Value $AgentRegistrationOutput.Trim()
            try {
                $AgentRegistration = $AgentRegistrationOutput | ConvertFrom-Json
            } catch {
                throw "ADH agent integration registration returned invalid JSON"
            }
            if ($null -eq $AgentRegistration) {
                throw "ADH agent integration registration returned no JSON"
            }
            if ($AgentRegistrationExitCode -ne 0 -or -not $AgentRegistration.ok) {
                $RegistrationReason = (@($AgentRegistration.error, $AgentRegistration.message) |
                    Where-Object { $_ }) -join ": "
                throw "ADH agent integration registration failed: $RegistrationReason"
            }
        }
        Complete-RefreshStep

        Start-RefreshStep 6 $TotalSteps "Clean previous payload"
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
        Complete-RefreshStep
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

    $Result = [ordered]@{
        ok = $true
        install_root = $InstallRoot
        payload_root = $PayloadRoot
        path_updated = [bool]$PathRepair.changed
        deprecated_path_entries_removed = [int]$PathRepair.deprecated_entries_removed
        shell_restart_required = [bool]$PathRepair.shell_restart_required
        agent_registration_updated = [bool]($ShouldRegisterAgent -and (
            $AgentRegistration.skill.updated -or $AgentRegistration.mcp.updated
        ))
        agent_skill_updated = [bool]($ShouldRegisterAgent -and $AgentRegistration.skill.updated)
        agent_mcp_configuration_updated = [bool]($ShouldRegisterAgent -and $AgentRegistration.mcp.updated)
        backup_cleanup_deferred = $BackupCleanupDeferred
        backup_path = if ($BackupCleanupDeferred) { $Backup } else { $null }
        log = $LogPath
    }
} catch {
    Fail-RefreshStep
    Show-RefreshFailureLog
    if ($InstalledRuntimeStopped -and (Test-Path -LiteralPath (Join-Path $InstallRoot "adh.exe") -PathType Leaf)) {
        # A failed pre-activation build must not leave the previous working
        # installation stopped. `adh start` is idempotent if rollback already
        # restarted it in the inner activation transaction.
        & (Join-Path $InstallRoot "adh.exe") start | Out-Null
    }
    throw
}

Write-Host "ADH refresh complete. Log: $LogPath"
if ($PathRepair.shell_restart_required) {
    Write-Host "Open a new terminal or restart the agent host to use the updated PATH."
}
$Result | ConvertTo-Json
