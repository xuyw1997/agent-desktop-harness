[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$Adh = Join-Path $RepoRoot "native\windows\target\x86_64-pc-windows-msvc\debug\adh.exe"
$InstallRoot = Join-Path $env:LOCALAPPDATA "ADH Dev"
$UserEnvironmentKey = "Registry::HKEY_CURRENT_USER\Environment"
$UserPathEntry = "%LOCALAPPDATA%\ADH Dev"

function Add-AdhDevToUserPath {
    $UserPath = Get-ItemPropertyValue `
        -LiteralPath $UserEnvironmentKey `
        -Name "Path" `
        -ErrorAction SilentlyContinue
    $Entries = @($UserPath -split ";" | ForEach-Object { $_.Trim() } | Where-Object { $_ })
    $HasEntry = @($Entries | Where-Object {
        $NormalizedEntry = $_ -replace "[\\/]+$", ""
        $NormalizedEntry -ieq $UserPathEntry -or $NormalizedEntry -ieq $InstallRoot
    }).Count -gt 0

    if (-not $HasEntry) {
        $UpdatedPath = if ($Entries.Count -eq 0) {
            $UserPathEntry
        } else {
            "$($Entries -join ';');$UserPathEntry"
        }
        if ($null -eq $UserPath) {
            New-ItemProperty `
                -LiteralPath $UserEnvironmentKey `
                -Name "Path" `
                -Value $UpdatedPath `
                -PropertyType ExpandString | Out-Null
        } else {
            Set-ItemProperty `
                -LiteralPath $UserEnvironmentKey `
                -Name "Path" `
                -Value $UpdatedPath
        }
        Write-Host "Added $UserPathEntry to the user PATH. Open a new PowerShell window to use 'adh'."
    } else {
        Write-Host "$UserPathEntry is already present in the user PATH."
    }

    # Keep commands later in this process working too. A script cannot rewrite
    # its parent PowerShell process, so an already-open caller must still reopen.
    $ProcessEntries = @($env:Path -split ";")
    if (-not @($ProcessEntries | Where-Object { ($_ -replace "[\\/]+$", "") -ieq $InstallRoot }).Count) {
        $env:Path = "$env:Path;$InstallRoot"
    }
}

function Install-AdhAgentIntegration {
    $InstalledAdh = Join-Path $InstallRoot "adh.exe"
    if (-not (Test-Path -LiteralPath $InstalledAdh -PathType Leaf)) {
        throw "The installed ADH CLI is missing: $InstalledAdh"
    }
    & $InstalledAdh install agent --client codex --scope user
    if ($LASTEXITCODE -ne 0) {
        throw "ADH agent skill installation or Codex MCP registration failed (exit $LASTEXITCODE)"
    }
    Write-Host "Installed the shared ADH agent skill and registered Codex MCP. Restart Codex to reload them."
}

if (-not (Test-Path -LiteralPath $Adh)) {
    throw "Windows CLI is not built for x86_64-pc-windows-msvc. Run scripts\dev\windows\build.ps1 first."
}

& $Adh dev install-windows --user
$InstallExitCode = $LASTEXITCODE
if ($InstallExitCode -ne 0) {
    exit $InstallExitCode
}

Add-AdhDevToUserPath
Install-AdhAgentIntegration
