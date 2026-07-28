$ErrorActionPreference = "Stop"
$InstallRoot = Join-Path $env:LOCALAPPDATA "Programs\ADH"
$Entries = @()
if (Test-Path -LiteralPath $InstallRoot) {
    $Entries = @(
        Get-ChildItem -LiteralPath $InstallRoot -Force -Recurse -ErrorAction SilentlyContinue |
            Select-Object -First 200 |
            ForEach-Object {
                [ordered]@{
                    relative_path = $_.FullName.Substring($InstallRoot.Length).TrimStart("\")
                    kind = if ($_.PSIsContainer) { "directory" } else { "file" }
                    size_bytes = if ($_.PSIsContainer) { $null } else { $_.Length }
                }
            }
    )
}
$Processes = @(
    Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
        Where-Object {
            ($_.ExecutablePath -and $_.ExecutablePath.StartsWith($InstallRoot, [StringComparison]::OrdinalIgnoreCase)) -or
            $_.Name -like "adh*.exe"
        } |
        ForEach-Object {
            [ordered]@{
                name = $_.Name
                pid = $_.ProcessId
                executable_path = $_.ExecutablePath
            }
        }
)
$Helpers = @(
    Get-ChildItem -LiteralPath $env:TEMP -Filter "adh-uninstall-helper-*.exe" -File -ErrorAction SilentlyContinue |
        ForEach-Object {
            [ordered]@{
                name = $_.Name
                size_bytes = $_.Length
                last_write_utc = $_.LastWriteTimeUtc.ToString("o")
            }
        }
)
[ordered]@{
    install_root = $InstallRoot
    root_exists = Test-Path -LiteralPath $InstallRoot
    entry_count = $Entries.Count
    entries = $Entries
    related_processes = $Processes
    uninstall_helpers = $Helpers
} | ConvertTo-Json -Depth 6
