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
& (Join-Path $PSScriptRoot "verify-windows.ps1") -PayloadRoot $PayloadRoot -ExpectedPublisher $ExpectedPublisher -RequireAuthenticode:$RequireAuthenticode
if ($LASTEXITCODE -ne 0) { throw "canonical payload verification failed" }

$Package = Get-Content -LiteralPath (Join-Path $RepoRoot "packaging\npm\package.json") -Raw | ConvertFrom-Json
$NpmVersion = $Package.version
# npm compatibility patches can reuse an unchanged native payload. Native
# artifact names, PE identity and Git tags follow the payload's own version.
$PayloadMetadata = Get-Content -LiteralPath (Join-Path $PayloadRoot "release-metadata.json") -Raw | ConvertFrom-Json
$Version = $PayloadMetadata.adh_version
if (-not $Version) { throw "canonical payload is missing adh_version" }
if ($env:GITHUB_REF_TYPE -eq "tag" -and $env:GITHUB_REF_NAME -ne "v$Version") {
    throw "release tag/version mismatch: tag=$($env:GITHUB_REF_NAME) package=v$Version"
}
$Prefix = "adh-$Version-windows-x64"
$GithubRoot = Join-Path $RepoRoot "dist\release\github"
$NpmStage = Join-Path $RepoRoot "dist\npm-staging\adh"
$NpmRelease = Join-Path $RepoRoot "dist\release\npm"
$WingetRelease = Join-Path $RepoRoot "dist\release\winget\manifests"
foreach ($root in @($GithubRoot, $NpmStage, $NpmRelease, $WingetRelease)) {
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $root | Out-Null
}

$Zip = Join-Path $GithubRoot "$Prefix.zip"
& $BootstrapPython -m tools.packaging.windows_release zip --payload-root $PayloadRoot --output $Zip --prefix $Prefix
if ($LASTEXITCODE -ne 0) { throw "deterministic ZIP packaging failed" }

$InstallerStub = Join-Path $PayloadRoot "adh.exe"
if (-not (Test-Path -LiteralPath $InstallerStub)) { throw "canonical ADH installer stub is missing: $InstallerStub" }
$Installer = Join-Path $GithubRoot "adh-windows-x64-installer.exe"
& $BootstrapPython -m tools.packaging.windows_release installer --payload-root $PayloadRoot --stub $InstallerStub --output $Installer
if ($LASTEXITCODE -ne 0) { throw "self-contained installer packaging failed" }
$InstallerIdentity = Get-Item -LiteralPath $Installer
if (-not $InstallerIdentity.VersionInfo.FileVersion.StartsWith($Version)) { throw "installer PE version mismatch" }
if ((Get-AuthenticodeSignature -LiteralPath $Installer).Status -ne "NotSigned") { throw "unsigned alpha installer has an unexpected signature state" }
$InstallScript = Join-Path $GithubRoot "install.ps1"
Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\windows\install.ps1") -Destination $InstallScript
$InstallerChecksum = Join-Path $GithubRoot "adh-windows-x64-installer.exe.sha256"
& $BootstrapPython -m tools.packaging.windows_release checksum --file $Installer --output $InstallerChecksum
if ($LASTEXITCODE -ne 0) { throw "installer checksum generation failed" }
& $BootstrapPython -m tools.packaging.windows_release checksums --file $Zip --file $Installer --file $InstallScript --output (Join-Path $GithubRoot "checksums.txt")
if ($LASTEXITCODE -ne 0) { throw "Windows channel checksum generation failed" }
& $BootstrapPython -m tools.packaging.windows_release winget --installer $Installer --output-root $WingetRelease
if ($LASTEXITCODE -ne 0) { throw "WinGet manifest generation failed" }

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

$NpmPackJson = (& $Npm.Source pack $NpmStage --pack-destination $NpmRelease --json | Out-String)
if ($LASTEXITCODE -ne 0) { throw "npm pack failed" }
$NpmPackResult = @($NpmPackJson | ConvertFrom-Json)
if ($NpmPackResult.Count -ne 1 -or $NpmPackResult[0].name -ne $Package.name -or $NpmPackResult[0].version -ne $NpmVersion) {
    throw "npm pack returned an unexpected package identity"
}
$Tgzs = @(Get-ChildItem -LiteralPath $NpmRelease -Filter *.tgz -File)
if ($Tgzs.Count -ne 1) { throw "npm pack must produce exactly one retained .tgz" }
& $BootstrapPython -m tools.packaging.windows_release checksum --file $Tgzs[0].FullName --output (Join-Path $NpmRelease "checksums.txt")
if ($LASTEXITCODE -ne 0) { throw "TGZ checksum generation failed" }

[ordered]@{
    ok = $true
    zip = $Zip
    installer = $Installer
    installer_checksum = $InstallerChecksum
    install_script = $InstallScript
    tgz = $Tgzs[0].FullName
    winget_manifests = $WingetRelease
    canonical_payload = $PayloadRoot
    runtime_version = $Version
    npm_version = $NpmVersion
    node_major = $NodeMajor
    npm_major = $NpmMajor
    npm_pack_count = 1
} | ConvertTo-Json
} finally {
    Pop-Location
}
