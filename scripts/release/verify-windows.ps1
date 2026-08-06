[CmdletBinding()]
param(
    [string]$PayloadRoot,
    [string]$ExpectedPublisher = $env:ADH_WINDOWS_SIGN_PUBLISHER,
    [switch]$RequireAuthenticode
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot
try {
if (-not $PayloadRoot) { $PayloadRoot = Join-Path $RepoRoot "dist\release\windows\x64" }
$BootstrapPython = Join-Path $RepoRoot ".venv\Scripts\python.exe"
if (-not (Test-Path -LiteralPath $BootstrapPython)) { throw "repository Python 3.12 is missing: $BootstrapPython" }
$VsWhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path -LiteralPath $VsWhere -PathType Leaf)) {
    throw "Visual Studio Installer discovery tool is missing: $VsWhere"
}
$VsInstallPath = @(& $VsWhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)[0]
if (-not $VsInstallPath) { throw "Visual Studio with the x64 C++ build tools is unavailable" }
$MsvcRoot = Join-Path $VsInstallPath "VC\Tools\MSVC"
$DumpBin = Get-ChildItem -LiteralPath $MsvcRoot -Filter dumpbin.exe -Recurse -File | Where-Object { $_.FullName -match '\\Host[xX]64\\[xX]64\\dumpbin\.exe$' } | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
if (-not $DumpBin) { throw "Visual Studio x64 dumpbin.exe is required" }

$ExpectedVersion = ((Get-Content -LiteralPath (Join-Path $RepoRoot "pyproject.toml") | Select-String '^version = "([^"]+)"$').Matches.Groups[1].Value)
$Binaries = @("adh.exe", "adhd.exe", "adh-windows-driver.exe", "adh-python-worker.exe")
$PeIdentities = [ordered]@{}
$SigningStatuses = @()
foreach ($name in $Binaries) {
    $path = Join-Path $PayloadRoot $name
    if (-not (Test-Path -LiteralPath $path)) { throw "release binary is missing: $path" }
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    if ($signature.Status -notin @("Valid", "NotSigned")) {
        throw "invalid Authenticode status for $name`: $($signature.Status)"
    }
    $IsSigned = $signature.Status -eq "Valid"
    if ($RequireAuthenticode -and -not $IsSigned) { throw "Authenticode signature is required: $name" }
    if ($IsSigned -and $ExpectedPublisher -and -not $signature.SignerCertificate.Subject.Contains($ExpectedPublisher)) {
        throw "publisher mismatch for $name`: $($signature.SignerCertificate.Subject)"
    }
    if ($IsSigned -and -not $signature.TimeStamperCertificate) { throw "timestamp is missing for $name" }
    $version = (Get-Item -LiteralPath $path).VersionInfo
    if (-not $version.FileVersion.StartsWith($ExpectedVersion) -or -not $version.ProductVersion.StartsWith($ExpectedVersion)) {
        throw "PE version mismatch for $name`: file=$($version.FileVersion), product=$($version.ProductVersion)"
    }
    $Headers = (& $DumpBin /headers $path | Out-String)
    if ($Headers -notmatch '8664 machine \(x64\)') { throw "$name is not an x64 PE image" }
    $Dependencies = (& $DumpBin /dependents $path | Out-String)
    if ($Dependencies -match '(?im)^\s*(vcruntime|msvcp|ucrtbase|api-ms-win-crt)[^\s]*\.dll\s*$') {
        throw "$name has a forbidden VC Redist dependency; the alpha requires static CRT/app-local closure"
    }
    $SigningStatus = if ($IsSigned) { "signed" } else { "unsigned" }
    $Publisher = if ($IsSigned) { $signature.SignerCertificate.Subject } else { $null }
    $CertificateThumbprint = if ($IsSigned) { $signature.SignerCertificate.Thumbprint } else { $null }
    $PeIdentities[$name] = [ordered]@{
        file_version = $version.FileVersion
        product_version = $version.ProductVersion
        architecture = "x86_64"
        signing_status = $SigningStatus
        publisher = $Publisher
        certificate_thumbprint = $CertificateThumbprint
        timestamped = $IsSigned
    }
    $SigningStatuses += $PeIdentities[$name].signing_status
}
if (@($SigningStatuses | Select-Object -Unique).Count -ne 1) { throw "mixed signed and unsigned ADH executables are not allowed" }
if ($SigningStatuses[0] -eq "signed") {
    $Publishers = @($PeIdentities.Values | ForEach-Object { $_.publisher } | Select-Object -Unique)
    if ($Publishers.Count -ne 1) { throw "signed ADH executables must use one publisher" }
}

$Manifest = Get-Content -LiteralPath (Join-Path $PayloadRoot "runtime-manifest.json") -Raw | ConvertFrom-Json
$Probes = @(
    @((Join-Path $PayloadRoot "adh.exe"), "--version"),
    @((Join-Path $PayloadRoot "adhd.exe"), "--identity"),
    @((Join-Path $PayloadRoot "adh-windows-driver.exe"), "--identity"),
    @((Join-Path $PayloadRoot "adh-python-worker.exe"), "--identity")
)
foreach ($probe in $Probes) {
    $value = (& $probe[0] $probe[1] | Out-String) | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "identity probe failed: $($probe[0])" }
    if ($value.adh_version -ne $Manifest.adh_version -or $value.runtime_id -ne $Manifest.runtime_id) {
        throw "component identity mismatch: $($probe[0])"
    }
}
$WorkerProbe = (& (Join-Path $PayloadRoot "adh-python-worker.exe") --probe | Out-String) | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or -not $WorkerProbe.ok) { throw "trusted worker/runtime probe failed" }
$Doctor = (& (Join-Path $PayloadRoot "adh.exe") doctor --json | Out-String) | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $Doctor.mode -ne "release") { throw "release-mode static Doctor probe failed" }

$MetadataRoot = Join-Path $RepoRoot "dist\release\metadata"
New-Item -ItemType Directory -Force -Path $MetadataRoot | Out-Null
$IdentityPath = Join-Path $MetadataRoot "windows-pe-identities.json"
$PeIdentities | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $IdentityPath -Encoding utf8
& $BootstrapPython -m tools.packaging.windows_release finalize --payload-root $PayloadRoot --pe-identities $IdentityPath
if ($LASTEXITCODE -ne 0) { throw "payload manifest/static verification failed" }

[ordered]@{
    ok = $true
    payload_root = $PayloadRoot
    code_signing = $SigningStatuses[0]
    publisher = $(if ($SigningStatuses[0] -eq "signed") { $PeIdentities[$Binaries[0]].publisher } else { $null })
    adh_version = $Manifest.adh_version
    runtime_id = $Manifest.runtime_id
    static_doctor_ready = $Doctor.ready
} | ConvertTo-Json
} finally {
    Pop-Location
}
