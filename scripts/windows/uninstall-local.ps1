[CmdletBinding()]
param([switch]$Preview)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$Python = Join-Path $RepoRoot '.venv\Scripts\python.exe'
$ConfigHelper = Join-Path $PSScriptRoot 'uninstall-agent-config.py'
$ProductRoot = Join-Path $env:LOCALAPPDATA 'Programs\ADH'
$RetiredRoot = Join-Path $env:LOCALAPPDATA 'ADH Dev'
$ReportRoot = Join-Path $RepoRoot ('.adh-work\uninstall-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
$PackageNames = @('@xuyuanwu/adh', '@adhq/adh')
. (Join-Path $PSScriptRoot 'uninstall-npm-prefixes.ps1')
$Npm = Get-Command npm.cmd -ErrorAction SilentlyContinue
$Prefixes = @(Join-Path $env:APPDATA 'npm')
if ($Npm) {
    $DetectedPrefix = (& $Npm.Source prefix --global --logs-max=0 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Cannot determine the npm global prefix.' }
    $Prefixes += $DetectedPrefix
}
$Prefixes += Join-Path $RepoRoot 'dist\npm-publish\smoke'
$Prefixes += @(Get-AccioNpmPrefixes -AppDataRoot $env:APPDATA)
$Prefixes = @($Prefixes | ForEach-Object { $_.TrimEnd('\') } | Select-Object -Unique)
$RuntimeRoots = @($ProductRoot, $RetiredRoot)
foreach ($prefix in $Prefixes) {
    foreach ($package in $PackageNames) {
        $RuntimeRoots += Join-Path $prefix ('node_modules\' + $package.Replace('/', '\'))
    }
}
$SkillRoots = @(
    (Join-Path $env:USERPROFILE '.agents\skills\adh'),
    (Join-Path $env:USERPROFILE '.codex\skills\adh')
)
if ($env:CODEX_HOME) { $SkillRoots += Join-Path $env:CODEX_HOME 'skills\adh' }
$DeleteRoots = @(@($RuntimeRoots) + @($SkillRoots) | ForEach-Object {
    $_.TrimEnd('\')
} | Select-Object -Unique)
$DataRoots = @(Join-Path $env:LOCALAPPDATA 'ADH')
$DataRoots += $env:ADH_DATA_ROOT
foreach ($environmentKey in @('HKCU:\Environment', 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment')) {
    $dataOverride = (Get-ItemProperty -LiteralPath $environmentKey -Name ADH_DATA_ROOT -ErrorAction SilentlyContinue).ADH_DATA_ROOT
    if ($dataOverride) { $DataRoots += $dataOverride }
}
$DataRoots = @($DataRoots | Where-Object { $_ } | Select-Object -Unique)
$Configs = @(
    (Join-Path $env:USERPROFILE '.codex\config.toml'),
    (Join-Path $RepoRoot '.codex\config.toml'),
    (Join-Path $env:APPDATA 'Claude\claude_desktop_config.json')
)
if ($env:CODEX_HOME) { $Configs += Join-Path $env:CODEX_HOME 'config.toml' }
$Configs = @($Configs | Select-Object -Unique)

function Test-Under([string]$Candidate, [string]$Root) {
    $candidateFull = $Candidate.Replace('/', '\').TrimEnd('\').ToLowerInvariant()
    $rootFull = $Root.Replace('/', '\').TrimEnd('\').ToLowerInvariant()
    return ($candidateFull -eq $rootFull) -or $candidateFull.StartsWith($rootFull + '\')
}

function Expand-KnownEnvironment([string]$Value) {
    foreach ($variable in @('LOCALAPPDATA', 'APPDATA', 'USERPROFILE')) {
        $replacement = (Get-Item -LiteralPath ('Env:\' + $variable)).Value
        $Value = ($Value -split ('(?i)%' + $variable + '%')) -join $replacement
    }
    return $Value
}

function Assert-SafeRoot([string]$Target) {
    $full = $Target.TrimEnd('\')
    if ($full -notmatch '^[A-Za-z]:\\' -or $full -match '[\\/](\.|\.\.)([\\/]|$)') {
        throw "Expected a fully qualified local path without dot segments: $full"
    }
    if ($full -notin $DeleteRoots) { throw "Not an approved ADH directory: $full" }
    foreach ($data in $DataRoots) {
        if ((Test-Under $data $full) -or (Test-Under $full $data)) {
            throw "Target overlaps preserved runtime data: $full"
        }
    }
    if (Test-Under $RepoRoot $full) { throw "Target contains the source repository: $full" }
    $ancestor = $full
    while ($ancestor) {
        if (Test-Path -LiteralPath $ancestor) {
            $item = Get-Item -LiteralPath $ancestor -Force
            if ($item.Attributes.ToString() -match 'ReparsePoint') {
                throw "Refusing junction or symbolic link: $ancestor"
            }
        }
        $ancestor = Split-Path -Parent $ancestor
    }
    if (Test-Path -LiteralPath $full) {
        $link = Get-ChildItem -LiteralPath $full -Force -Recurse -ErrorAction Stop |
            Where-Object { $_.Attributes.ToString() -match 'ReparsePoint' } |
            Select-Object -First 1
        if ($link) { throw "Refusing recursive deletion containing a link: $($link.FullName)" }
    }
}

function Get-AdhProcesses {
    Get-CimInstance Win32_Process | Where-Object {
        $path = $_.ExecutablePath
        $matched = $false
        if ($path) {
            foreach ($root in $RuntimeRoots) {
                if (Test-Under $path $root) { $matched = $true; break }
            }
            # Stop only known native ADH binaries in this checkout, not its
            # general-purpose Python environment or unrelated Python programs.
            if ((Test-Under $path (Join-Path $RepoRoot 'native\windows\target')) -and
                $_.Name -in @('adh.exe', 'adhd.exe', 'adh-windows-driver.exe', 'adh-python-worker.exe')) {
                $matched = $true
            }
        }
        $matched
    }
}

$TranscriptStarted = $false
try {
    Write-Host 'ADH local uninstall: close Accio/Codex/Claude and active ADH jobs before running.'
    Write-Host 'Runtime data and repository source/build artifacts will be preserved.'
    $DataRoots = @($DataRoots | ForEach-Object {
        $expanded = Expand-KnownEnvironment $_
        if ($expanded -notmatch '^[A-Za-z]:\\' -or $expanded -match '%|[\\/](\.|\.\.)([\\/]|$)') {
            throw "Cannot safely resolve preserved data path: $expanded"
        }
        $expanded
    })
    foreach ($root in $DeleteRoots) { Assert-SafeRoot $root }
    if (-not (Test-Path -LiteralPath $Python)) { throw "Required repository Python is missing: $Python" }
    & $Python $ConfigHelper --check --backup $ReportRoot @Configs
    if ($LASTEXITCODE -ne 0) { throw 'Agent configuration preflight failed; nothing was removed.' }
    if ($Preview) {
        Write-Host 'PREVIEW ONLY - no files, processes or configuration changed.'
        $DeleteRoots | ForEach-Object { Write-Host "Remove if present: $_" }
        Get-AdhProcesses | Select-Object ProcessId, Name, ExecutablePath | Format-Table -AutoSize
        $DataRoots | ForEach-Object { Write-Host "PRESERVE: $_" }
        exit 0
    }

    New-Item -ItemType Directory -Path $ReportRoot -Force | Out-Null
    Start-Transcript -LiteralPath (Join-Path $ReportRoot 'uninstall.log') | Out-Null
    $TranscriptStarted = $true
    $Prefixes | ForEach-Object { Write-Host "Checking npm prefix: $_" }
    # Deregister first so a restarted host cannot launch the old MCP server.
    & $Python $ConfigHelper --backup $ReportRoot @Configs
    if ($LASTEXITCODE -ne 0) { throw 'Failed to remove agent configuration; stopping.' }
    $pathBefore = (Get-ItemProperty -LiteralPath 'HKCU:\Environment' -Name Path -ErrorAction SilentlyContinue).Path
    $pathBefore | Set-Content -LiteralPath (Join-Path $ReportRoot 'user-path.txt') -Encoding UTF8
    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        $running = @(Get-AdhProcesses)
        if (-not $running.Count) { break }
        foreach ($process in $running) {
            Write-Host "Stopping $($process.Name), PID $($process.ProcessId)"
            # Recheck the current executable in case the process exited/PID was reused.
            $current = Get-Process -Id $process.ProcessId -ErrorAction SilentlyContinue
            if ($current -and $current.Path -eq $process.ExecutablePath) {
                $current | Stop-Process -Force -ErrorAction Stop
            }
        }
        Start-Sleep -Milliseconds 500
    }
    if (@(Get-AdhProcesses).Count) { throw 'ADH processes are restarting. Close the agent hosts and retry.' }

    foreach ($prefix in $Prefixes) {
        foreach ($package in $PackageNames) {
            $packageRoot = Join-Path $prefix ('node_modules\' + $package.Replace('/', '\'))
            if (Test-Path -LiteralPath $packageRoot) {
                if (-not $Npm) { throw "npm.cmd is required to uninstall $packageRoot" }
                Assert-SafeRoot $packageRoot
                & $Npm.Source uninstall --global --prefix $prefix --ignore-scripts --no-audit --no-fund --logs-max=0 $package
                if ($LASTEXITCODE -ne 0) { throw "npm uninstall failed for $package in $prefix" }
            }
        }
        # Clean only orphaned npm shims whose content identifies an ADH package.
        foreach ($name in @('adh', 'adh.cmd', 'adh.ps1')) {
            $shim = Join-Path $prefix $name
            if ((Test-Path -LiteralPath $shim -PathType Leaf) -and
                ((Get-Content -LiteralPath $shim -Raw) -match '@(?:adhq|xuyuanwu)[\\/]adh[\\/]')) {
                if ((Get-Item -LiteralPath $shim -Force).Attributes.ToString() -match 'ReparsePoint') {
                    throw "Refusing linked shim: $shim"
                }
                Remove-Item -LiteralPath $shim -Force
            }
        }
    }
    foreach ($root in $DeleteRoots) {
        Assert-SafeRoot $root
        if (Test-Path -LiteralPath $root) {
            Write-Host "Removing: $root"
            Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction Stop
        }
    }
    $filteredPath = @($pathBefore -split ';' | Where-Object {
        $entry = Expand-KnownEnvironment ($_.Trim().Trim('"'))
        $keep = $true
        if ($entry -match '^[A-Za-z]:\\') {
            foreach ($root in $RuntimeRoots) {
                if (Test-Under $entry $root) { $keep = $false; break }
            }
        }
        $keep
    }) -join ';'
    if ($filteredPath -ne $pathBefore) { Set-ItemProperty -LiteralPath 'HKCU:\Environment' -Name Path -Value $filteredPath }
    $uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ADH'
    if (Test-Path -LiteralPath $uninstallKey) {
        $registration = Get-ItemProperty -LiteralPath $uninstallKey
        if ($registration.InstallLocation -and (Test-Under $registration.InstallLocation $ProductRoot)) {
            Remove-Item -LiteralPath $uninstallKey -Recurse -Force
        } else { throw 'Unexpected ADH uninstall registry entry; left intact for inspection.' }
    }
    foreach ($root in $DeleteRoots) {
        if (Test-Path -LiteralPath $root) { throw "Directory remains: $root" }
    }
    Write-Host ''
    Write-Host "SUCCESS: ADH removed from the checked locations ($($Prefixes.Count) npm prefixes), with supported agent integrations removed." -ForegroundColor Green
    $DataRoots | ForEach-Object { Write-Host "Runtime data preserved: $_" }
    Write-Host "Configuration backups and log: $ReportRoot"
    Write-Host 'Sign out/in (or restart Windows) to ensure all terminals receive the updated PATH.'
    Write-Host 'For Accio: reopen the host, then use accio-adh check and follow next_action (install when missing).'
    Write-Host 'For a standalone terminal: npm.cmd install -g @xuyuanwu/adh@latest --registry=https://registry.npmjs.org'
    Write-Host 'Verify: adh.cmd --version'
    Write-Host 'Verify: adh.cmd start'
    Write-Host 'Verify: adh.cmd doctor --json'
    Write-Host 'Reconnect: adh.cmd install agent --client codex --scope user'
} catch {
    Write-Host "UNINSTALL INCOMPLETE: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host 'Runtime data was not deliberately removed. Close agent hosts or restart Windows, then retry.'
    Write-Host "Log/backups (if created): $ReportRoot"
    exit 1
} finally {
    if ($TranscriptStarted) { Stop-Transcript | Out-Null }
}
