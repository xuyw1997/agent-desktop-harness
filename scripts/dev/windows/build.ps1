[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$Cargo = Join-Path $RepoRoot ".cargo-home\bin\cargo.exe"
if (-not (Test-Path -LiteralPath $Cargo)) {
    $Cargo = (Get-Command cargo -ErrorAction Stop).Source
}

$VsDevCmd = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\Tools\VsDevCmd.bat"
if (-not (Test-Path -LiteralPath $VsDevCmd)) {
    throw "Visual Studio Build Tools developer command file was not found: $VsDevCmd"
}

$Manifest = Join-Path $RepoRoot "native\windows\Cargo.toml"
$Target = Join-Path $RepoRoot "native\windows\target"
$RustTarget = "x86_64-pc-windows-msvc"
$Command = 'call "{0}" -arch=amd64 -host_arch=amd64 >nul && set "CARGO_TARGET_DIR={1}" && "{2}" build --manifest-path "{3}" --workspace --target {4}' -f $VsDevCmd, $Target, $Cargo, $Manifest, $RustTarget
& cmd.exe /d /s /c $Command
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}
