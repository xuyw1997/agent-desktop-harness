$ErrorActionPreference = "Stop"
$Adh = Join-Path $env:LOCALAPPDATA "Programs\ADH\payload\adh.exe"
if (-not (Test-Path -LiteralPath $Adh)) { throw "ADH is not installed: $Adh" }
$Session = (& $Adh start_session | Out-String) | ConvertFrom-Json
try {
    Write-Host "ADH session $($Session.session_id); enter one Python cell per line, or :quit."
    while ($true) {
        $Source = Read-Host ">>>"
        if ($Source -in @(':quit', ':exit')) { break }
        & $Adh run_python --session-id $Session.session_id --code $Source
    }
} finally {
    & $Adh close_session --session-id $Session.session_id | Out-Null
}
