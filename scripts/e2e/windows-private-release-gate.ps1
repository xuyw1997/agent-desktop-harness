[CmdletBinding()]
param(
    [ValidatePattern("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")]
    [string]$Repository = "xuyw1997/agent-desktop-harness",

    [ValidatePattern("^[A-Za-z0-9._-]+$")]
    [string]$Tag = "v0.1.0",

    [ValidatePattern("^[A-Za-z0-9._-]+$")]
    [string]$InstallerAssetName,

    [ValidatePattern("^[A-Za-z0-9._-]+$")]
    [string]$ChecksumsAssetName = "checksums.txt",

    [ValidatePattern("^[A-Za-z_][A-Za-z0-9_]*$")]
    [string]$TokenEnvironmentVariable = "ADH_GITHUB_TOKEN",

    [switch]$NonInteractive,

    [string]$GateRoot = "C:\ADH-Remote-Installer-Gate",

    [ValidateSet("codex", "claude")]
    [string]$AgentClient
)

$ErrorActionPreference = "Stop"

if (-not $InstallerAssetName) {
    $Version = $Tag -replace "^v", ""
    $InstallerAssetName = "adh-$Version-windows-x64-installer.exe"
}

$RemoteGate = Join-Path $PSScriptRoot "windows-remote-installer-gate.ps1"
if (-not (Test-Path -LiteralPath $RemoteGate -PathType Leaf)) {
    throw "Remote installer gate was not found beside this script: $RemoteGate"
}
Write-Host "Checking clean-VM prerequisites..."
& $RemoteGate -ValidateOnly | Out-Null

$TokenItem = Get-Item -Path "Env:$TokenEnvironmentVariable" -ErrorAction SilentlyContinue
$Token = if ($TokenItem) { $TokenItem.Value } else { $null }
if (-not $Token) {
    if ($NonInteractive) {
        throw "$TokenEnvironmentVariable is required in non-interactive mode"
    }
    $SecureToken = Read-Host "GitHub fine-grained token (Contents: read for $Repository)" -AsSecureString
    $Credential = [pscredential]::new("token", $SecureToken)
    $Token = $Credential.GetNetworkCredential().Password
}
if (-not $Token) {
    throw "GitHub token is empty"
}

$ApiHeaders = @{
    Accept = "application/vnd.github+json"
    Authorization = "Bearer $Token"
    "X-GitHub-Api-Version" = "2022-11-28"
    "User-Agent" = "adh-private-release-gate"
}
$AssetDownloadHeaders = @{
    Accept = "application/octet-stream"
    Authorization = "Bearer $Token"
    "X-GitHub-Api-Version" = "2022-11-28"
    "User-Agent" = "adh-private-release-gate"
}

$ReleaseApi = "https://api.github.com/repos/$Repository/releases/tags/$Tag"
$ChecksumsFile = $null
try {
    Write-Host "Resolving private release $Repository@$Tag..."
    $Release = Invoke-RestMethod -Uri $ReleaseApi -Headers $ApiHeaders -Method Get -UseBasicParsing

    $InstallerAssets = @($Release.assets | Where-Object { $_.name -eq $InstallerAssetName })
    if ($InstallerAssets.Count -ne 1) {
        throw "Expected exactly one release asset named '$InstallerAssetName', found $($InstallerAssets.Count)"
    }
    $ChecksumsAssets = @($Release.assets | Where-Object { $_.name -eq $ChecksumsAssetName })
    if ($ChecksumsAssets.Count -ne 1) {
        throw "Expected exactly one release asset named '$ChecksumsAssetName', found $($ChecksumsAssets.Count)"
    }

    $InstallerAsset = $InstallerAssets[0]
    $ChecksumsAsset = $ChecksumsAssets[0]
    $ChecksumsFile = New-TemporaryFile
    Invoke-WebRequest -Uri $ChecksumsAsset.url -Headers $AssetDownloadHeaders -OutFile $ChecksumsFile.FullName -UseBasicParsing

    $ChecksumMatches = @()
    foreach ($ChecksumLine in @(Get-Content -LiteralPath $ChecksumsFile.FullName)) {
        $ChecksumParts = @($ChecksumLine.Trim() -split "\s+", 2)
        if ($ChecksumParts.Count -eq 2 -and $ChecksumParts[1] -eq $InstallerAssetName) {
            $ChecksumMatches += $ChecksumParts[0]
        }
    }
    if ($ChecksumMatches.Count -ne 1 -or $ChecksumMatches[0] -notmatch "^[0-9A-Fa-f]{64}$") {
        throw "checksums.txt must contain exactly one valid SHA-256 entry for '$InstallerAssetName'"
    }
    $InstallerSha256 = $ChecksumMatches[0]

    Write-Host "Downloading and exercising authenticated release asset '$InstallerAssetName'..."
    $GateParameters = @{
        InstallerUrl = [uri]$InstallerAsset.url
        InstallerSha256 = $InstallerSha256
        InstallerRequestHeaders = $AssetDownloadHeaders
        GateRoot = $GateRoot
    }
    if ($AgentClient) {
        $GateParameters.AgentClient = $AgentClient
    }
    $LifecycleJson = (& $RemoteGate @GateParameters | Out-String)
    $Lifecycle = $LifecycleJson | ConvertFrom-Json

    [ordered]@{
        ok = [bool]$Lifecycle.ok
        repository = $Repository
        tag = $Tag
        release_id = $Release.id
        release_prerelease = [bool]$Release.prerelease
        installer_asset = $InstallerAssetName
        installer_sha256 = $InstallerSha256.ToLowerInvariant()
        authenticated_download = $true
        lifecycle = $Lifecycle
    } | ConvertTo-Json -Depth 5
} finally {
    if ($ChecksumsFile -and (Test-Path -LiteralPath $ChecksumsFile.FullName)) {
        Remove-Item -LiteralPath $ChecksumsFile.FullName -Force
    }
    $Token = $null
    $SecureToken = $null
    $Credential = $null
}
