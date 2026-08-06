[CmdletBinding()]
param(
    [switch]$Offline,
    [string]$PayloadRoot,
    [string]$SymbolsRoot
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot
try {
$ReleaseRoot = Join-Path $RepoRoot "dist\release"
New-Item -ItemType Directory -Force -Path $ReleaseRoot | Out-Null
$ReleaseRoot = (Resolve-Path $ReleaseRoot).Path
if (-not $PayloadRoot) { $PayloadRoot = Join-Path $ReleaseRoot "windows\x64" }
if (-not $SymbolsRoot) { $SymbolsRoot = Join-Path $ReleaseRoot "symbols\windows\x64" }
if ($PayloadRoot -notlike "$ReleaseRoot\*" -or $SymbolsRoot -notlike "$ReleaseRoot\*") {
    throw "release output roots must remain under $ReleaseRoot"
}

$BootstrapPython = Join-Path $RepoRoot ".venv\Scripts\python.exe"
if (-not (Test-Path -LiteralPath $BootstrapPython)) {
    throw "release tooling requires the repository Python 3.12 environment: $BootstrapPython"
}
& $BootstrapPython (Join-Path $RepoRoot "tools\packaging\runtime_manifest.py") --check
if ($LASTEXITCODE -ne 0) { throw "runtime manifest drift" }

$RuntimeStageScript = Join-Path $RepoRoot "scripts\runtime\stage-python-runtime.ps1"
if ($Offline) {
    & $RuntimeStageScript -Offline
} else {
    & $RuntimeStageScript
}
if ($LASTEXITCODE -ne 0) { throw "locked Python runtime staging failed" }

$env:CARGO_TARGET_DIR = Join-Path $RepoRoot "native\windows\target"
$NativeWorkspace = Join-Path $RepoRoot "native\windows"
$RepositoryCargoHome = Join-Path $RepoRoot ".cargo-home"
$RepositoryRustupHome = Join-Path $RepoRoot ".rustup-home"
$RepositoryCargo = Join-Path $RepositoryCargoHome "bin\cargo.exe"
$UseRepositoryToolchain = Test-Path -LiteralPath $RepositoryCargo -PathType Leaf
if ($UseRepositoryToolchain) {
    $env:CARGO_HOME = $RepositoryCargoHome
    $env:RUSTUP_HOME = $RepositoryRustupHome
    $Cargo = $RepositoryCargo
} else {
    $CargoCommand = Get-Command cargo.exe -ErrorAction SilentlyContinue
    if (-not $CargoCommand) {
        throw "Cargo is unavailable; install the pinned toolchain from native/windows/rust-toolchain.toml"
    }
    $Cargo = $CargoCommand.Source
}

Push-Location $NativeWorkspace
try {
    $CargoVersion = (& $Cargo --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "Cargo version probe failed: $Cargo" }
} finally {
    Pop-Location
}
if ($CargoVersion -notmatch '^cargo 1\.85\.1(?:\s|$)') {
    throw "Cargo version does not match native/windows/rust-toolchain.toml: $CargoVersion"
}

$VsWhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path -LiteralPath $VsWhere -PathType Leaf)) {
    throw "Visual Studio Installer discovery tool is missing: $VsWhere"
}
$VsInstallPath = @(& $VsWhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)[0]
if (-not $VsInstallPath) { throw "Visual Studio with the x64 C++ build tools is unavailable" }
$VsDevCmd = Join-Path $VsInstallPath "Common7\Tools\VsDevCmd.bat"
if (-not (Test-Path -LiteralPath $VsDevCmd -PathType Leaf)) { throw "Visual Studio developer command is missing: $VsDevCmd" }

$ToolchainEnvironment = if ($UseRepositoryToolchain) {
    'set "CARGO_HOME={0}" && set "RUSTUP_HOME={1}" && ' -f $env:CARGO_HOME, $env:RUSTUP_HOME
} else {
    ""
}
$BuildCommand = 'call "{0}" -arch=amd64 -host_arch=amd64 >nul && set "CARGO_TARGET_DIR={1}" && {2}cd /d "{3}" && "{4}" build --locked --release --manifest-path Cargo.toml --workspace --target x86_64-pc-windows-msvc' -f $VsDevCmd, $env:CARGO_TARGET_DIR, $ToolchainEnvironment, $NativeWorkspace, $Cargo
& cmd.exe /d /s /c $BuildCommand
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

foreach ($root in @($PayloadRoot, $SymbolsRoot)) {
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $root | Out-Null
}
$NativeRoot = Join-Path $env:CARGO_TARGET_DIR "x86_64-pc-windows-msvc\release"
foreach ($name in @("adh.exe", "adhd.exe", "adh-windows-driver.exe", "adh-python-worker.exe")) {
    $source = Join-Path $NativeRoot $name
    if (-not (Test-Path -LiteralPath $source)) { throw "release binary is missing: $source" }
    Copy-Item -LiteralPath $source -Destination (Join-Path $PayloadRoot $name)
}
foreach ($name in @("adh.pdb", "adhd.pdb", "adh_windows_driver.pdb", "adh_python_worker.pdb")) {
    $source = Join-Path $NativeRoot $name
    if (-not (Test-Path -LiteralPath $source)) { throw "private symbol is missing: $source" }
    Copy-Item -LiteralPath $source -Destination (Join-Path $SymbolsRoot $name)
}

$RuntimeSource = Join-Path $RepoRoot "dist\runtime-staging\windows\x64\python-runtime"
Copy-Item -LiteralPath $RuntimeSource -Destination (Join-Path $PayloadRoot "python-runtime") -Recurse
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\runtime-manifest.json") -Destination (Join-Path $PayloadRoot "runtime-manifest.json")
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\python-runtime.lock.json") -Destination $PayloadRoot
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\python-base-requirements.lock") -Destination $PayloadRoot
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\THIRD_PARTY_NOTICES.txt") -Destination $PayloadRoot
$SkillDestination = Join-Path $PayloadRoot "skills\adh"
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $SkillDestination) | Out-Null
Copy-Item -LiteralPath (Join-Path $RepoRoot "skills\adh") -Destination $SkillDestination -Recurse
$SmokeDestination = Join-Path $PayloadRoot "tests\smoke"
New-Item -ItemType Directory -Force -Path $SmokeDestination | Out-Null
foreach ($SmokeRegistryFile in @("cases.yaml", "fixtures.json", "cleanups.json")) {
    Copy-Item -LiteralPath (Join-Path $RepoRoot "tests\smoke\$SmokeRegistryFile") -Destination $SmokeDestination
}
Copy-Item -LiteralPath (Join-Path $RepoRoot "tests\smoke\scripts") -Destination (Join-Path $SmokeDestination "scripts") -Recurse

$Revision = (& git -C $RepoRoot rev-parse HEAD).Trim()
$Epoch = [int64]((& git -C $RepoRoot show -s --format=%ct HEAD).Trim())
$Metadata = Join-Path $PayloadRoot "release-metadata.json"
& $BootstrapPython -m tools.packaging.windows_release metadata --output $Metadata --source-revision $Revision --source-date-epoch $Epoch
if ($LASTEXITCODE -ne 0) { throw "release metadata generation failed" }

[ordered]@{
    ok = $true
    phase = "unsigned_payload"
    payload_root = $PayloadRoot
    symbols_root = $SymbolsRoot
    target_dir = $env:CARGO_TARGET_DIR
    architecture = "x86_64"
    arm64 = "unavailable"
} | ConvertTo-Json
} finally {
    Pop-Location
}
