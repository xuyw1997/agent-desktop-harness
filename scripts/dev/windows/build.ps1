[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$env:CARGO_HOME = Join-Path $RepoRoot ".cargo-home"
$env:RUSTUP_HOME = Join-Path $RepoRoot ".rustup-home"
$Cargo = Join-Path $RepoRoot ".cargo-home\bin\cargo.exe"
if (-not (Test-Path -LiteralPath $Cargo)) {
    $Cargo = (Get-Command cargo -ErrorAction Stop).Source
}

$VsDevCmd = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\Tools\VsDevCmd.bat"
if (-not (Test-Path -LiteralPath $VsDevCmd)) {
    throw "Visual Studio Build Tools developer command file was not found: $VsDevCmd"
}

$NativeWorkspace = Join-Path $RepoRoot "native\windows"
$Target = Join-Path $RepoRoot "native\windows\target"
$RustTarget = "x86_64-pc-windows-msvc"
$Command = 'call "{0}" -arch=amd64 -host_arch=amd64 >nul && set "CARGO_TARGET_DIR={1}" && cd /d "{2}" && "{3}" build --locked --manifest-path Cargo.toml --workspace --target {4}' -f $VsDevCmd, $Target, $NativeWorkspace, $Cargo, $RustTarget
& cmd.exe /d /s /c $Command
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$RuntimeSource = Join-Path $RepoRoot "dist\runtime-staging\windows\x64\python-runtime"
$PayloadRoot = Join-Path $Target "$RustTarget\debug"
if (-not (Test-Path -LiteralPath (Join-Path $RuntimeSource "python.exe"))) {
    throw "Stage 5 embedded runtime is not staged; run scripts/runtime/stage-python-runtime.ps1 first"
}
$RuntimeDestination = Join-Path $PayloadRoot "python-runtime"
if (Test-Path -LiteralPath $RuntimeDestination) {
    Remove-Item -LiteralPath $RuntimeDestination -Recurse -Force
}
Copy-Item -LiteralPath $RuntimeSource -Destination $RuntimeDestination -Recurse
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\runtime-manifest.dev.json") -Destination (Join-Path $PayloadRoot "runtime-manifest.dev.json")

$SkillSource = Join-Path $RepoRoot "skills\adh"
$SkillDestination = Join-Path $PayloadRoot "skills\adh"
if (Test-Path -LiteralPath $SkillDestination) {
    Remove-Item -LiteralPath $SkillDestination -Recurse -Force
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $SkillDestination) | Out-Null
Copy-Item -LiteralPath $SkillSource -Destination $SkillDestination -Recurse
