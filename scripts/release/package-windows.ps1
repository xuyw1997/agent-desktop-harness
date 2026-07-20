[CmdletBinding()]
param(
    [string]$PayloadRoot,
    [string]$ExpectedPublisher = $env:ADH_WINDOWS_SIGN_PUBLISHER,
    [switch]$RequireAuthenticode
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not $PayloadRoot) { $PayloadRoot = Join-Path $RepoRoot "dist\release\windows\x64" }
$BootstrapPython = Join-Path $RepoRoot ".venv\Scripts\python.exe"
& (Join-Path $PSScriptRoot "verify-windows.ps1") -PayloadRoot $PayloadRoot -ExpectedPublisher $ExpectedPublisher -RequireAuthenticode:$RequireAuthenticode
if ($LASTEXITCODE -ne 0) { throw "canonical payload verification failed" }

$Package = Get-Content -LiteralPath (Join-Path $RepoRoot "packaging\npm\package.json") -Raw | ConvertFrom-Json
$Version = $Package.version
$Prefix = "adh-$Version-windows-x64"
$GithubRoot = Join-Path $RepoRoot "dist\release\github"
$NpmStage = Join-Path $RepoRoot "dist\npm-staging\adh"
$NpmRelease = Join-Path $RepoRoot "dist\release\npm"
foreach ($root in @($GithubRoot, $NpmStage, $NpmRelease)) {
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $root | Out-Null
}

$Zip = Join-Path $GithubRoot "$Prefix.zip"
& $BootstrapPython -m tools.packaging.windows_release zip --payload-root $PayloadRoot --output $Zip --prefix $Prefix
if ($LASTEXITCODE -ne 0) { throw "deterministic ZIP packaging failed" }
& $BootstrapPython -m tools.packaging.windows_release checksum --file $Zip --output (Join-Path $GithubRoot "checksums.txt")
if ($LASTEXITCODE -ne 0) { throw "ZIP checksum generation failed" }

Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\npm\package.json") -Destination $NpmStage
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\npm\README.md") -Destination $NpmStage
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\npm\bin") -Destination (Join-Path $NpmStage "bin") -Recurse
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\npm\scripts") -Destination (Join-Path $NpmStage "scripts") -Recurse
$NpmPayload = Join-Path $NpmStage "dist\windows\x64"
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $NpmPayload) | Out-Null
Copy-Item -LiteralPath $PayloadRoot -Destination $NpmPayload -Recurse
& $BootstrapPython -m tools.packaging.windows_release compare --payload-root $PayloadRoot --copy-root $NpmPayload
if ($LASTEXITCODE -ne 0) { throw "npm payload differs from canonical payload" }

$Node = Get-Command node.exe -ErrorAction SilentlyContinue
$Npm = Get-Command npm.cmd -ErrorAction SilentlyContinue
if (-not $Node -or -not $Npm) { throw "official Node.js/npm installation is required for the real npm package gate" }
$Toolchain = Get-Content -LiteralPath (Join-Path $RepoRoot "packaging\node-toolchain.json") -Raw | ConvertFrom-Json
$NodeMajor = [int]((& $Node.Source --version).Trim().TrimStart('v').Split('.')[0])
$NpmMajor = [int]((& $Npm.Source --version).Trim().Split('.')[0])
if ($NodeMajor -ne $Toolchain.node_major -or $NpmMajor -ne $Toolchain.npm_major) {
    throw "Node/npm major mismatch: required $($Toolchain.node_major)/$($Toolchain.npm_major), got $NodeMajor/$NpmMajor"
}

& $Npm.Source pack $NpmStage --pack-destination $NpmRelease --json
if ($LASTEXITCODE -ne 0) { throw "npm pack failed" }
$Tgzs = @(Get-ChildItem -LiteralPath $NpmRelease -Filter *.tgz -File)
if ($Tgzs.Count -ne 1) { throw "npm pack must produce exactly one retained .tgz" }
& $BootstrapPython -m tools.packaging.windows_release checksum --file $Tgzs[0].FullName --output (Join-Path $NpmRelease "checksums.txt")
if ($LASTEXITCODE -ne 0) { throw "TGZ checksum generation failed" }

[ordered]@{
    ok = $true
    zip = $Zip
    tgz = $Tgzs[0].FullName
    canonical_payload = $PayloadRoot
    node_major = $NodeMajor
    npm_major = $NpmMajor
    npm_pack_count = 1
} | ConvertTo-Json
