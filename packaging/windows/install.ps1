[CmdletBinding()]
param(
    [ValidatePattern("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")]
    [string]$Repository = "xuyw1997/agent-desktop-harness",

    [ValidatePattern("^(latest|[A-Za-z0-9._-]+)$")]
    [string]$Tag = "latest",

    [ValidatePattern("^[A-Za-z0-9._-]+$")]
    [string]$InstallerAssetName = "adh-windows-x64-installer.exe",

    [ValidatePattern("^[A-Za-z0-9._-]+$")]
    [string]$ChecksumAssetName = "adh-windows-x64-installer.exe.sha256",

    [string]$GitHubToken,

    [ValidateSet("codex", "claude")]
    [string]$AgentClient
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$MinimumWindowsBuild = 26100
$InstallRoot = Join-Path $env:LOCALAPPDATA "Programs\ADH"
$AdhPath = Join-Path $InstallRoot "payload\adh.exe"
$TemporaryMarker = $null
$TemporaryRoot = $null

function Get-ReleaseAsset {
    param(
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][hashtable]$ApiHeaders
    )

    $ReleaseEndpoint = if ($Tag -eq "latest") {
        "https://api.github.com/repos/$Repository/releases/latest"
    } else {
        "https://api.github.com/repos/$Repository/releases/tags/$Tag"
    }
    $Release = Invoke-RestMethod -Uri $ReleaseEndpoint -Headers $ApiHeaders -Method Get -UseBasicParsing
    $Matches = @($Release.assets | Where-Object { $_.name -eq $Name })
    if ($Matches.Count -ne 1) {
        throw "Expected exactly one release asset named '$Name', found $($Matches.Count)"
    }
    return $Matches[0]
}

function Receive-ReleaseAsset {
    param(
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][string]$Destination,
        [Parameter(Mandatory = $true)][hashtable]$ApiHeaders,
        [Parameter(Mandatory = $true)][hashtable]$AssetHeaders
    )

    if ($GitHubToken) {
        $Asset = Get-ReleaseAsset -Name $Name -ApiHeaders $ApiHeaders
        Invoke-WebRequest -Uri $Asset.url -Headers $AssetHeaders -OutFile $Destination -UseBasicParsing
        return
    }
    $ReleasePath = if ($Tag -eq "latest") { "latest/download" } else { "download/$Tag" }
    $Url = "https://github.com/$Repository/releases/$ReleasePath/$Name"
    Invoke-WebRequest -Uri $Url -OutFile $Destination -UseBasicParsing
}

try {
    $Architecture = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    if ($Architecture -ne "AMD64") {
        throw "ADH requires Windows x64; detected architecture=$Architecture"
    }
    $WindowsVersion = Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion"
    $WindowsBuild = [int]$WindowsVersion.CurrentBuildNumber
    if ($WindowsBuild -lt $MinimumWindowsBuild) {
        throw "ADH requires Windows 11 24H2 build $MinimumWindowsBuild or newer; detected build=$WindowsBuild"
    }

    $ApiHeaders = @{
        Accept = "application/vnd.github+json"
        "X-GitHub-Api-Version" = "2022-11-28"
        "User-Agent" = "adh-install-bootstrap"
    }
    $AssetHeaders = @{
        Accept = "application/octet-stream"
        "X-GitHub-Api-Version" = "2022-11-28"
        "User-Agent" = "adh-install-bootstrap"
    }
    if ($GitHubToken) {
        $ApiHeaders.Authorization = "Bearer $GitHubToken"
        $AssetHeaders.Authorization = "Bearer $GitHubToken"
    }

    $TemporaryMarker = New-TemporaryFile
    Remove-Item -LiteralPath $TemporaryMarker.FullName -Force
    $TemporaryRoot = $TemporaryMarker.FullName + ".d"
    New-Item -ItemType Directory -Path $TemporaryRoot | Out-Null
    $InstallerPath = Join-Path $TemporaryRoot $InstallerAssetName
    $ChecksumPath = Join-Path $TemporaryRoot $ChecksumAssetName

    Write-Host "Downloading ADH installer from $Repository@$Tag..."
    Receive-ReleaseAsset -Name $ChecksumAssetName -Destination $ChecksumPath -ApiHeaders $ApiHeaders -AssetHeaders $AssetHeaders
    Receive-ReleaseAsset -Name $InstallerAssetName -Destination $InstallerPath -ApiHeaders $ApiHeaders -AssetHeaders $AssetHeaders

    $ChecksumMatches = @()
    foreach ($Line in @(Get-Content -LiteralPath $ChecksumPath)) {
        $Parts = @($Line.Trim() -split "\s+", 2)
        if ($Parts.Count -eq 2 -and $Parts[1] -eq $InstallerAssetName -and $Parts[0] -match "^[0-9A-Fa-f]{64}$") {
            $ChecksumMatches += $Parts[0]
        }
    }
    if ($ChecksumMatches.Count -ne 1) {
        throw "Checksum asset must contain exactly one valid SHA-256 entry for '$InstallerAssetName'"
    }
    $ExpectedSha256 = $ChecksumMatches[0]
    $ActualSha256 = (Get-FileHash -LiteralPath $InstallerPath -Algorithm SHA256).Hash
    if ($ActualSha256 -ne $ExpectedSha256) {
        throw "ADH installer checksum mismatch: expected=$ExpectedSha256 actual=$ActualSha256"
    }

    Write-Host "Installing ADH..."
    & $InstallerPath install --silent | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "ADH installer failed with exit code $LASTEXITCODE"
    }
    if (-not (Test-Path -LiteralPath $AdhPath -PathType Leaf)) {
        throw "ADH installer did not create the expected executable: $AdhPath"
    }
    if ($AgentClient) {
        & $AdhPath install agent --client $AgentClient --scope user | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "ADH agent integration failed for $AgentClient with exit code $LASTEXITCODE"
        }
    }

    [ordered]@{
        ok = $true
        repository = $Repository
        tag = $Tag
        installer_asset = $InstallerAssetName
        installer_sha256 = $ActualSha256.ToLowerInvariant()
        install_root = $InstallRoot
        adh_path = $AdhPath
        agent_client = $AgentClient
    } | ConvertTo-Json
} finally {
    if ($TemporaryRoot -and (Test-Path -LiteralPath $TemporaryRoot)) {
        Remove-Item -LiteralPath $TemporaryRoot -Recurse -Force
    }
    $GitHubToken = $null
}
