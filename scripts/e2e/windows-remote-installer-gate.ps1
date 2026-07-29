[CmdletBinding(DefaultParameterSetName = "Installer")]
param(
    [Parameter(Mandatory = $true, ParameterSetName = "Installer")][uri]$InstallerUrl,
    [Parameter(Mandatory = $true, ParameterSetName = "Installer")][ValidatePattern("^[0-9A-Fa-f]{64}$")][string]$InstallerSha256,
    [hashtable]$InstallerRequestHeaders,
    [Parameter(Mandatory = $true, ParameterSetName = "Bootstrap")][string]$BootstrapPath,
    [Parameter(Mandatory = $true, ParameterSetName = "Bootstrap")][ValidatePattern("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")][string]$BootstrapRepository,
    [Parameter(Mandatory = $true, ParameterSetName = "Bootstrap")][ValidatePattern("^[A-Za-z0-9._-]+$")][string]$BootstrapTag,
    [Parameter(ParameterSetName = "Bootstrap")][string]$BootstrapGitHubToken,
    [string]$GateRoot = "C:\ADH-Remote-Installer-Gate",
    [ValidateSet("codex", "claude")][string]$AgentClient,
    [Parameter(Mandatory = $true, ParameterSetName = "Validate")][switch]$ValidateOnly
)

$ErrorActionPreference = "Stop"
$WindowsVersion = Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion"
$WindowsBuild = [int]$WindowsVersion.CurrentBuildNumber
$WindowsDisplayVersion = "$($WindowsVersion.DisplayVersion)"
$Culture = (Get-Culture).Name
$RustCommand = Get-Command rustc.exe -ErrorAction SilentlyContinue
$SystemPythonCommands = @(
    Get-Command python.exe -All -ErrorAction SilentlyContinue |
        Where-Object { $_.Source -notlike "*\Microsoft\WindowsApps\python*.exe" }
)
if ($WindowsBuild -lt 26100) {
    throw "Windows 11 24H2 build 26100 or newer is required; detected build=$WindowsBuild display_version=$WindowsDisplayVersion"
}
if ($Culture -ne "en-US") { throw "clean VM locale must be en-US; detected locale=$Culture" }
if ($RustCommand -or $SystemPythonCommands.Count -gt 0) {
    $UnexpectedCommands = @($RustCommand) + @($SystemPythonCommands)
    $UnexpectedCommands = @($UnexpectedCommands | Where-Object { $_ } | ForEach-Object { $_.Source }) -join ", "
    throw "remote clean VM must not expose Rust or system Python on PATH; detected=$UnexpectedCommands"
}
if ($ValidateOnly) {
    [ordered]@{
        ok = $true
        windows_build = $WindowsBuild
        windows_display_version = $WindowsDisplayVersion
        locale = $Culture
        rust_on_path = $false
        system_python_on_path = $false
    } | ConvertTo-Json
    return
}
if (Test-Path -LiteralPath $GateRoot) { Remove-Item -LiteralPath $GateRoot -Recurse -Force }
New-Item -ItemType Directory -Force -Path $GateRoot | Out-Null
$Installer = Join-Path $GateRoot "adh-installer.exe"
$DataRoot = Join-Path $GateRoot "data"
$env:ADH_DATA_ROOT = $DataRoot

if ($PSCmdlet.ParameterSetName -eq "Bootstrap") {
    if (-not (Test-Path -LiteralPath $BootstrapPath -PathType Leaf)) {
        throw "install bootstrap was not found: $BootstrapPath"
    }
    $BootstrapAuthenticated = [bool]$BootstrapGitHubToken
    try {
        $BootstrapJson = (& $BootstrapPath -Repository $BootstrapRepository -Tag $BootstrapTag -GitHubToken $BootstrapGitHubToken | Out-String)
    } finally {
        $BootstrapGitHubToken = $null
    }
    $BootstrapResult = $BootstrapJson | ConvertFrom-Json
    if (-not $BootstrapResult.ok) { throw "install bootstrap did not report success" }
    $ActualSha256 = "$($BootstrapResult.installer_sha256)".ToUpperInvariant()
} else {
    $DownloadParameters = @{
        Uri = $InstallerUrl
        OutFile = $Installer
        UseBasicParsing = $true
    }
    if ($InstallerRequestHeaders) {
        $DownloadParameters.Headers = $InstallerRequestHeaders
    }
    Invoke-WebRequest @DownloadParameters
    $ActualSha256 = (Get-FileHash -LiteralPath $Installer -Algorithm SHA256).Hash
    if ($ActualSha256 -ne $InstallerSha256.ToUpperInvariant()) {
        throw "remote installer checksum mismatch: expected=$InstallerSha256 actual=$ActualSha256"
    }

    & $Installer install --silent | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "remote installer failed" }
}
$InstallRoot = Join-Path $env:LOCALAPPDATA "Programs\ADH"
$Adh = Join-Path $InstallRoot "payload\adh.exe"
$Uninstaller = Join-Path $InstallRoot "adh-uninstall.exe"
if (-not (Test-Path -LiteralPath $Adh) -or -not (Test-Path -LiteralPath $Uninstaller)) {
    throw "remote installer did not create the expected per-user layout"
}
& $Adh start | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer could not start ADH" }
$Doctor = (& $Adh doctor --json | Out-String) | ConvertFrom-Json
if (-not $Doctor.ready -or $Doctor.install.install_channel -ne "windows_installer") {
    throw "remote installer Doctor gate failed"
}
& $Adh run_python --code "print('remote installer ok')" | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer embedded Python gate failed" }
$SmokeScript = Join-Path $PSScriptRoot "..\windows\smoke.ps1"
& $SmokeScript -AdhPath $Adh run --tier S0 --platform windows | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer S0 smoke failed" }
$S1SmokeOutput = (& $SmokeScript -AdhPath $Adh run --tier S1 --platform windows | Out-String)
$S1SmokeExitCode = $LASTEXITCODE
if ($S1SmokeExitCode -ne 0) {
    Write-Host $S1SmokeOutput
    throw "remote installer S1 smoke failed with exit code $S1SmokeExitCode"
}
if ($AgentClient) {
    & $Adh install agent --client $AgentClient --scope user | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "remote installer agent integration failed for $AgentClient" }
}
& $Adh stop | Out-Null
& $Uninstaller uninstall --silent | Out-Null
if ($LASTEXITCODE -ne 0) { throw "remote installer uninstall failed" }
$UninstallWaitAttempts = 700
for ($Attempt = 0; (Test-Path -LiteralPath $InstallRoot) -and $Attempt -lt $UninstallWaitAttempts; $Attempt++) {
    Start-Sleep -Milliseconds 100
}
if (Test-Path -LiteralPath $InstallRoot) {
    $Residue = @(
        Get-ChildItem -LiteralPath $InstallRoot -Force -Recurse -ErrorAction SilentlyContinue |
            ForEach-Object { $_.FullName.Substring($InstallRoot.Length).TrimStart('\') }
    ) -join ", "
    $RelatedProcesses = @(
        Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
            Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($InstallRoot, [StringComparison]::OrdinalIgnoreCase) } |
            ForEach-Object { "$($_.Name):$($_.ProcessId)" }
    ) -join ", "
    throw "remote installer root remained after uninstall; residue=$Residue; related_processes=$RelatedProcesses"
}
if (-not (Test-Path -LiteralPath $DataRoot)) { throw "remote installer removed ADH_DATA_ROOT" }

[ordered]@{
    ok = $true
    installer_url = if ($InstallerUrl) { $InstallerUrl.AbsoluteUri } else { $null }
    installer_sha256 = $ActualSha256
    bootstrap_install = $PSCmdlet.ParameterSetName -eq "Bootstrap"
    authenticated_download = [bool]($InstallerRequestHeaders -or $BootstrapAuthenticated)
    install_channel = $Doctor.install.install_channel
    agent_client = $AgentClient
    data_root_preserved = $true
} | ConvertTo-Json
