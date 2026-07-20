[CmdletBinding()]
param(
    [switch]$Offline
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$RuntimeLockPath = Join-Path $RepoRoot "packaging\python-runtime.lock.json"
$BaseLockPath = Join-Path $RepoRoot "packaging\python-base-requirements.lock"
$ManifestPath = Join-Path $RepoRoot "packaging\runtime-manifest.dev.json"
$CacheRoot = Join-Path $RepoRoot "dist\runtime-cache\windows\x64"
$StageRoot = Join-Path $RepoRoot "dist\runtime-staging\windows\x64"
$RuntimeRoot = Join-Path $StageRoot "python-runtime"
$WheelRoot = Join-Path $CacheRoot "wheels"
$RuntimeLock = Get-Content -LiteralPath $RuntimeLockPath -Raw | ConvertFrom-Json
$BaseLock = Get-Content -LiteralPath $BaseLockPath -Raw | ConvertFrom-Json
$Archive = Join-Path $CacheRoot $RuntimeLock.artifact
$Url = "https://github.com/astral-sh/python-build-standalone/releases/download/{0}/{1}" -f $RuntimeLock.provider_release, [uri]::EscapeDataString($RuntimeLock.artifact)

New-Item -ItemType Directory -Force -Path $CacheRoot, $WheelRoot | Out-Null
if (-not (Test-Path -LiteralPath $Archive)) {
    if ($Offline) {
        throw "locked runtime archive is not cached: $Archive"
    }
    Invoke-WebRequest -Uri $Url -OutFile $Archive
}
$ActualHash = (Get-FileHash -LiteralPath $Archive -Algorithm SHA256).Hash.ToLowerInvariant()
if ($ActualHash -ne $RuntimeLock.upstream_sha256) {
    throw "runtime archive checksum mismatch: expected $($RuntimeLock.upstream_sha256), got $ActualHash"
}

if (Test-Path -LiteralPath $StageRoot) {
    Remove-Item -LiteralPath $StageRoot -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $StageRoot | Out-Null
& tar.exe -xzf $Archive -C $StageRoot
if ($LASTEXITCODE -ne 0) {
    throw "failed to extract locked runtime archive"
}
$Extracted = Join-Path $StageRoot "python"
if (-not (Test-Path -LiteralPath (Join-Path $Extracted "python.exe"))) {
    throw "provider archive did not contain python/python.exe"
}
Move-Item -LiteralPath $Extracted -Destination $RuntimeRoot

$Requirements = Join-Path $CacheRoot "requirements.lock.txt"
$Lines = foreach ($Package in $BaseLock.packages) {
    $Hashes = ($Package.sha256 | ForEach-Object { " --hash=sha256:$_" }) -join ""
    "$($Package.name)==$($Package.version)$Hashes"
}
Set-Content -LiteralPath $Requirements -Value $Lines -Encoding utf8

$BootstrapPython = Join-Path $RepoRoot ".venv\Scripts\python.exe"
if (-not (Test-Path -LiteralPath $BootstrapPython)) {
    throw "development bootstrap Python is missing: $BootstrapPython"
}
if (-not $Offline) {
    & $BootstrapPython -m pip download --require-hashes --only-binary=:all: --platform win_amd64 --python-version 3.12 --implementation cp --abi cp312 --dest $WheelRoot --requirement $Requirements
    if ($LASTEXITCODE -ne 0) {
        throw "failed to download the locked base package wheels"
    }
}

$BasePackages = Join-Path $RuntimeRoot "base-packages"
New-Item -ItemType Directory -Force -Path $BasePackages | Out-Null
$Python = Join-Path $RuntimeRoot "python.exe"
& $Python -I -m pip install --no-compile --no-index --no-deps --require-hashes --find-links $WheelRoot --target $BasePackages --requirement $Requirements
if ($LASTEXITCODE -ne 0) {
    throw "failed to install locked base packages into the embedded runtime"
}
Copy-Item -LiteralPath (Join-Path $RepoRoot "adh") -Destination (Join-Path $BasePackages "adh") -Recurse
$SmokePackage = Join-Path $BasePackages "tests\smoke"
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $SmokePackage) | Out-Null
Copy-Item -LiteralPath (Join-Path $RepoRoot "tests\smoke") -Destination $SmokePackage -Recurse
Copy-Item -LiteralPath $ManifestPath -Destination (Join-Path $RuntimeRoot "runtime-manifest.json")
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\THIRD_PARTY_NOTICES.txt") -Destination (Join-Path $RuntimeRoot "THIRD_PARTY_NOTICES.txt")

function Remove-BasePackageBytecode {
    Get-ChildItem -LiteralPath $BasePackages -Recurse -File -Filter *.pyc -ErrorAction SilentlyContinue | ForEach-Object {
        if ($_.FullName -notlike "$BasePackages\*") { throw "refusing to remove bytecode outside base-packages" }
        Remove-Item -LiteralPath $_.FullName -Force
    }
    Get-ChildItem -LiteralPath $BasePackages -Recurse -Directory -Filter __pycache__ -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | ForEach-Object {
        if ($_.FullName -notlike "$BasePackages\*") { throw "refusing to remove cache outside base-packages" }
        Remove-Item -LiteralPath $_.FullName -Recurse -Force
    }
}
Remove-BasePackageBytecode

$Smoke = @'
import json, pathlib, sys, sysconfig
root = pathlib.Path(sys.executable).resolve().parent
sys.path.insert(0, str(root / "base-packages"))
import _ssl, _sqlite3, jinja2, jsonschema, pydantic, rich, robot, typer
from pydantic_core import _pydantic_core
from rpds import rpds as _rpds
manifest = json.loads((root / "runtime-manifest.json").read_text(encoding="utf-8"))
assert sys.version_info[:3] == (3, 12, 13)
assert sys.implementation.cache_tag == "cpython-312"
assert pathlib.Path(_pydantic_core.__file__).suffix == ".pyd"
assert pathlib.Path(_rpds.__file__).suffix == ".pyd"
assert manifest["python_abi"] == "cp312"
print(json.dumps({"ok": True, "version": sys.version.split()[0], "runtime_id": manifest["runtime_id"]}))
'@
$SmokePath = Join-Path $CacheRoot "runtime-smoke.py"
Set-Content -LiteralPath $SmokePath -Value $Smoke -Encoding utf8
$env:PYTHONDONTWRITEBYTECODE = "1"
& $Python -I $SmokePath
if ($LASTEXITCODE -ne 0) {
    throw "embedded runtime import smoke failed"
}
Remove-BasePackageBytecode

[ordered]@{
    ok = $true
    runtime_root = $RuntimeRoot
    archive_sha256 = $ActualHash
    package_count = @($BaseLock.packages).Count
} | ConvertTo-Json
