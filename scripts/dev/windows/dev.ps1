[CmdletBinding()]
param(
    [ValidateSet("refresh", "mcp", "cli", "check", "benchmark", "status", "stop")]
    [string]$Action = "refresh",
    [switch]$Online,
    [switch]$SkipRuntime,
    [switch]$WithSmoke,
    [switch]$InstalledMcp
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$Python = Join-Path $RepoRoot ".venv\Scripts\python.exe"
$AdhDev = Join-Path $env:LOCALAPPDATA "ADH Dev\adh.exe"
$env:ADH_DATA_ROOT = Join-Path $RepoRoot ".adh-dev"

function Assert-File([string]$Path, [string]$Message) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw $Message }
}

function Start-AdhSilently {
    Assert-File $AdhDev "ADH Dev is not installed; run refresh.cmd first"
    & $AdhDev dev start-daemon | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "failed to start ADH Dev (exit $LASTEXITCODE)" }
}

function Stop-AdhSilently {
    if (Test-Path -LiteralPath $AdhDev -PathType Leaf) {
        & $AdhDev dev stop-daemon | Out-Null
        $StopExitCode = $LASTEXITCODE
        $DaemonPath = Join-Path (Split-Path -Parent $AdhDev) "adhd.exe"
        $DriverPath = Join-Path (Split-Path -Parent $AdhDev) "adh-windows-driver.exe"
        $Deadline = (Get-Date).AddSeconds(2)
        do {
            $Remaining = @(Get-Process adhd, adh-windows-driver -ErrorAction SilentlyContinue | Where-Object {
                $_.Path -ieq $DaemonPath -or $_.Path -ieq $DriverPath
            })
            if ($Remaining.Count -eq 0) { return }
            Start-Sleep -Milliseconds 100
        } while ((Get-Date) -lt $Deadline)

        # A daemon can have lost its pipe while stuck in bootstrap. Only force
        # processes whose executable path belongs to this ADH Dev installation.
        $Remaining | Stop-Process -Force
        Start-Sleep -Milliseconds 250
        $Remaining = @(Get-Process adhd, adh-windows-driver -ErrorAction SilentlyContinue | Where-Object {
            $_.Path -ieq $DaemonPath -or $_.Path -ieq $DriverPath
        })
        if ($Remaining.Count -ne 0) {
            throw "failed to stop ADH Dev (exit $StopExitCode)"
        }
    }
}

function Show-RefreshFailureLog {
    if (Test-Path -LiteralPath $script:RefreshLog -PathType Leaf) {
        Write-Host "Last 40 log lines ($script:RefreshLog):"
        Get-Content -LiteralPath $script:RefreshLog -Tail 40 | Write-Host
    }
}

function Invoke-RefreshStep(
    [int]$Number,
    [int]$Total,
    [string]$Label,
    [scriptblock]$Operation
) {
    $Detailed = $VerbosePreference -eq "Continue"
    if ($Detailed) {
        Write-Host "[$Number/$Total] $Label"
    } else {
        Write-Host -NoNewline "[$Number/$Total] $Label... "
        Add-Content -LiteralPath $script:RefreshLog -Value "`r`n[$Number/$Total] $Label"
    }

    try {
        if ($Detailed) {
            & $Operation
        } else {
            # Windows PowerShell 5 wraps a native program's stderr as a
            # NativeCommandError when ErrorActionPreference is Stop. Cargo
            # writes normal success progress to stderr, so capture it with
            # Continue and let each operation judge the real exit code.
            $PreviousErrorActionPreference = $ErrorActionPreference
            try {
                $ErrorActionPreference = "Continue"
                & $Operation *>> $script:RefreshLog
            } finally {
                $ErrorActionPreference = $PreviousErrorActionPreference
            }
        }
    } catch {
        if (-not $Detailed) {
            Write-Host "FAILED"
            Show-RefreshFailureLog
        }
        throw
    }

    if (-not $Detailed) {
        Write-Host "done"
    }
}

switch ($Action) {
    "refresh" {
        Assert-File $Python "repository Python is missing; create .venv and install -e .[dev,test]"
        $script:RefreshLog = Join-Path $env:ADH_DATA_ROOT "logs\refresh.log"
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $script:RefreshLog) | Out-Null
        Set-Content -LiteralPath $script:RefreshLog -Value "ADH Dev refresh $(Get-Date -Format o)"
        $TotalSteps = 5

        Invoke-RefreshStep 1 $TotalSteps "Stop existing services" {
            Stop-AdhSilently
        }
        if (-not $SkipRuntime) {
            Invoke-RefreshStep 2 $TotalSteps "Stage embedded Python" {
                $RuntimeScript = Join-Path $RepoRoot "scripts\runtime\stage-python-runtime.ps1"
                $RuntimeArguments = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $RuntimeScript)
                if (-not $Online) { $RuntimeArguments += "-Offline" }
                & powershell.exe @RuntimeArguments
                if ($LASTEXITCODE -ne 0) { throw "embedded Python staging failed (exit $LASTEXITCODE)" }
            }
        } elseif ($VerbosePreference -eq "Continue") {
            Write-Host "[2/$TotalSteps] Stage embedded Python (skipped)"
        } else {
            Write-Host "[2/$TotalSteps] Stage embedded Python... skipped"
        }

        Invoke-RefreshStep 3 $TotalSteps "Build native binaries" {
            & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "build.ps1")
            if ($LASTEXITCODE -ne 0) { throw "native debug build failed (exit $LASTEXITCODE)" }
        }
        Invoke-RefreshStep 4 $TotalSteps "Install CLI, runtime, skill, and Codex MCP" {
            & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "install.ps1")
            if ($LASTEXITCODE -ne 0) { throw "ADH Dev installation failed (exit $LASTEXITCODE)" }
        }
        Invoke-RefreshStep 5 $TotalSteps "Verify installation" {
            & $AdhDev --version
            if ($LASTEXITCODE -ne 0) { throw "ADH version probe failed" }
            & $AdhDev dev doctor --json
            if ($LASTEXITCODE -ne 0) { throw "ADH Doctor probe failed" }
            & $AdhDev dev windows driver-status --json
            if ($LASTEXITCODE -ne 0) { throw "ADH driver probe failed" }
            & $AdhDev python --code "6 * 7" --json
            if ($LASTEXITCODE -ne 0) { throw "ADH trusted-Python probe failed" }
            & $AdhDev mcp status --client codex --scope user
            if ($LASTEXITCODE -ne 0) { throw "ADH Codex MCP status or inventory probe failed" }
        }

        Write-Host "ADH Dev refresh complete. Log: $script:RefreshLog"
        Write-Host "Open a new PowerShell window if the 'adh' command is not visible yet."
    }
    "mcp" {
        if (-not $InstalledMcp) {
            Assert-File $Python "repository Python is missing; create .venv and install -e .[dev,test]"
        }
        Start-AdhSilently
        Set-Location $RepoRoot
        if ($InstalledMcp) { & $AdhDev mcp } else { & $Python -m adh mcp }
        exit $LASTEXITCODE
    }
    "cli" {
        Assert-File $Python "repository Python is missing; create .venv and install -e .[dev,test]"
        Start-AdhSilently
        Set-Location $RepoRoot
        & $Python -m adh python
        exit $LASTEXITCODE
    }
    "check" {
        Assert-File $Python "repository Python is missing; create .venv and install -e .[dev,test]"
        Set-Location $RepoRoot
        $PytestTemp = Join-Path $env:ADH_DATA_ROOT "pytest"
        New-Item -ItemType Directory -Force -Path $env:ADH_DATA_ROOT | Out-Null
        & $Python -m pytest tests\contract\windows_protocol tests\contract\windows_first_usable -q -p no:cacheprovider --basetemp $PytestTemp
        if ($LASTEXITCODE -ne 0) { throw "Python contract tests failed (exit $LASTEXITCODE)" }
        if ($WithSmoke) {
            Start-AdhSilently
            & $AdhDev dev smoke run --tier S0 --platform windows
            if ($LASTEXITCODE -ne 0) { throw "Windows S0 smoke failed (exit $LASTEXITCODE)" }
            & $AdhDev dev smoke run --tier S1 --platform windows
            if ($LASTEXITCODE -ne 0) { throw "Windows S1 smoke failed (exit $LASTEXITCODE)" }
        }
    }
    "benchmark" {
        Start-AdhSilently
        & $AdhDev python --code "None" --json | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "ADH benchmark warmup failed (exit $LASTEXITCODE)" }
        $Samples = @()
        for ($Index = 0; $Index -lt 12; $Index++) {
            $Elapsed = (Measure-Command {
                & $AdhDev python --code "None" --json | Out-Null
            }).TotalMilliseconds
            if ($LASTEXITCODE -ne 0) { throw "ADH benchmark cell failed (exit $LASTEXITCODE)" }
            $Samples += $Elapsed
        }
        $Sorted = @($Samples | Sort-Object)
        $P50 = $Sorted[5]
        $Workflow = ($Samples | Measure-Object -Sum).Sum
        $Evidence = [ordered]@{
            ok = ($P50 -lt 1000 -and $Workflow -lt 16800)
            sample_count = 12
            samples_ms = $Samples
            p50_ms = $P50
            workflow_ms = $Workflow
            baseline_outer_overhead_ms = 84000
            speedup_vs_baseline = 84000 / $Workflow
            gates = [ordered]@{
                p50_under_1000_ms = ($P50 -lt 1000)
                workflow_speedup_at_least_5x = ($Workflow -lt 16800)
            }
        }
        $EvidencePath = Join-Path $env:ADH_DATA_ROOT "logs\stage8-cli-benchmark.json"
        $Evidence | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $EvidencePath -Encoding UTF8
        $Evidence | ConvertTo-Json -Depth 4
        if (-not $Evidence.ok) { throw "Stage 8 CLI performance gate failed; see $EvidencePath" }
    }
    "status" {
        Assert-File $AdhDev "ADH Dev is not installed; run refresh.cmd first"
        & $AdhDev --version
        if ($LASTEXITCODE -ne 0) { throw "ADH version probe failed (exit $LASTEXITCODE)" }
        & $AdhDev dev doctor --json
        if ($LASTEXITCODE -ne 0) { throw "ADH Doctor probe failed (exit $LASTEXITCODE)" }
        & $AdhDev dev status --json
        & $AdhDev dev windows driver-status --json
    }
    "stop" {
        Stop-AdhSilently
        [ordered]@{ ok = $true; stopped = $true; install = $AdhDev } | ConvertTo-Json
    }
}
