[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$Adh = Join-Path $RepoRoot "native\windows\target\debug\adh.exe"
if (-not (Test-Path -LiteralPath $Adh)) {
    throw "Stage 2 CLI is not built. Run scripts\dev\windows\build.ps1 first."
}

& $Adh dev install-windows --user
exit $LASTEXITCODE
