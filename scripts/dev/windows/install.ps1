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

function Install-AdhAgentSkill {
    $SkillSource = Join-Path $InstallRoot "skills\adh"
    $UserSkillsRoot = Join-Path $env:USERPROFILE ".agents\skills"
    $SkillDestination = Join-Path $UserSkillsRoot "adh"
    $SkillStaging = Join-Path $UserSkillsRoot "adh.staging-$PID"

    if (-not (Test-Path -LiteralPath (Join-Path $SkillSource "SKILL.md") -PathType Leaf)) {
        throw "The installed ADH payload does not contain skills\adh\SKILL.md: $SkillSource"
    }

    New-Item -ItemType Directory -Force -Path $UserSkillsRoot | Out-Null
    if (Test-Path -LiteralPath $SkillStaging) {
        Remove-Item -LiteralPath $SkillStaging -Recurse -Force
    }
    Copy-Item -LiteralPath $SkillSource -Destination $SkillStaging -Recurse
    if (Test-Path -LiteralPath $SkillDestination) {
        Remove-Item -LiteralPath $SkillDestination -Recurse -Force
    }
    Move-Item -LiteralPath $SkillStaging -Destination $SkillDestination
    Write-Host "Installed the ADH agent skill at $SkillDestination."
}

function Install-AdhCodexMcp {
    $InstalledAdh = Join-Path $InstallRoot "adh.exe"
    if (-not (Test-Path -LiteralPath $InstalledAdh -PathType Leaf)) {
        throw "The installed ADH CLI is missing: $InstalledAdh"
    }
    & $InstalledAdh install mcp --client codex --scope user
    if ($LASTEXITCODE -ne 0) {
        throw "ADH Codex MCP registration or four-tool inventory probe failed (exit $LASTEXITCODE)"
    }
    Write-Host "Registered the ADH MCP server for Codex. Restart Codex to refresh its tool inventory."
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
Install-AdhAgentSkill
Install-AdhCodexMcp
