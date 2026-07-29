[CmdletBinding(PositionalBinding = $false)]
param(
    [string]$AdhPath = (Join-Path $env:LOCALAPPDATA "Programs\ADH\payload\adh.exe"),
    [string]$RegistryPath,
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$SmokeArguments
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path -LiteralPath $AdhPath -PathType Leaf)) { throw "ADH executable is missing: $AdhPath" }
$PayloadRoot = Split-Path -Parent (Resolve-Path -LiteralPath $AdhPath).Path
$Python = Join-Path $PayloadRoot "python-runtime\python.exe"
$BasePackages = Join-Path $PayloadRoot "python-runtime\base-packages"
if (-not (Test-Path -LiteralPath $Python -PathType Leaf)) { throw "ADH bundled Python is missing: $Python" }
if (-not (Test-Path -LiteralPath $BasePackages -PathType Container)) { throw "ADH base packages are missing: $BasePackages" }
if (-not $RegistryPath) { $RegistryPath = Join-Path $PayloadRoot "tests\smoke\cases.yaml" }
if (-not (Test-Path -LiteralPath $RegistryPath -PathType Leaf)) { throw "ADH smoke registry is missing: $RegistryPath" }
$PreviousBasePackages = $env:ADH_SMOKE_BASE_PACKAGES
$env:ADH_SMOKE_BASE_PACKAGES = $BasePackages
try {
    $Bootstrap = "import os,sys; sys.path.insert(0, os.environ['ADH_SMOKE_BASE_PACKAGES']); from adh.smoke_tool import main; main(sys.argv[1:])"
    & $Python -I -c $Bootstrap @SmokeArguments --registry $RegistryPath
    exit $LASTEXITCODE
} finally {
    $env:ADH_SMOKE_BASE_PACKAGES = $PreviousBasePackages
}
