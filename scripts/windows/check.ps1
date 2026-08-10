[CmdletBinding()]
param([switch]$WithSmoke)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Python = Join-Path $RepoRoot ".venv\Scripts\python.exe"
if (-not (Test-Path -LiteralPath $Python)) { throw "repository Python is missing: $Python" }
$PytestTemp = Join-Path $RepoRoot ".adh-work\pytest"
& $Python -m pytest (Join-Path $RepoRoot "tests\contract\windows_protocol") (Join-Path $RepoRoot "tests\contract\windows_first_usable") -q -p no:cacheprovider --basetemp $PytestTemp
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& $Python (Join-Path $RepoRoot "scripts\generate_robot_library_skill_reference.py") --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($WithSmoke) {
    & (Join-Path $PSScriptRoot "smoke.ps1") run --tier S0 --platform windows
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & (Join-Path $PSScriptRoot "smoke.ps1") run --tier S1 --platform windows
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
