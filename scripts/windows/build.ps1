[CmdletBinding()]
param([switch]$Online)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Arguments = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", (Join-Path $RepoRoot "scripts\release\build-windows.ps1"))
if (-not $Online) { $Arguments += "-Offline" }
& powershell.exe @Arguments
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $RepoRoot "scripts\release\verify-windows.ps1")
exit $LASTEXITCODE
