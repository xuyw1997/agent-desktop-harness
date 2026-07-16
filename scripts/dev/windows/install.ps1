[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$Adh = Join-Path $RepoRoot "native\windows\target\x86_64-pc-windows-msvc\debug\adh.exe"
if (-not (Test-Path -LiteralPath $Adh)) {
    throw "Windows CLI is not built for x86_64-pc-windows-msvc. Run scripts\dev\windows\build.ps1 first."
}

& $Adh dev install-windows --user
exit $LASTEXITCODE
