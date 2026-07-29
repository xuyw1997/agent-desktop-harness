[CmdletBinding()]
param(
    [int]$Samples = 12
)

$ErrorActionPreference = "Stop"
$Adh = Join-Path $env:LOCALAPPDATA "Programs\ADH\payload\adh.exe"
if (-not (Test-Path -LiteralPath $Adh -PathType Leaf)) {
    throw "ADH is not installed at $Adh; run scripts\windows\refresh.cmd first"
}

$Started = (& $Adh start_session | Out-String) | ConvertFrom-Json
$SessionId = [string]$Started.session_id
$Durations = @()
try {
    & $Adh run_python --session-id $SessionId --code "None" | Out-Null
    foreach ($Index in 1..$Samples) {
        $Watch = [Diagnostics.Stopwatch]::StartNew()
        & $Adh run_python --session-id $SessionId --code "None" | Out-Null
        $Watch.Stop()
        $Durations += $Watch.Elapsed.TotalMilliseconds
    }
} finally {
    & $Adh close_session --session-id $SessionId | Out-Null
}

$Ordered = @($Durations | Sort-Object)
[ordered]@{
    ok = $true
    samples = $Samples
    p50_ms = $Ordered[[Math]::Floor(($Ordered.Count - 1) / 2)]
    total_ms = ($Durations | Measure-Object -Sum).Sum
} | ConvertTo-Json
