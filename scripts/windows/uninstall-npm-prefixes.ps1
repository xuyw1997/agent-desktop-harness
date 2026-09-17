# Read-only discovery for the local uninstaller. Accio's bundled Node installs
# global packages beside node.exe, outside the ordinary user's npm prefix.
function Get-AccioNpmPrefixes([string]$AppDataRoot) {
    $accioRoot = Join-Path $AppDataRoot 'Accio'
    $installRoot = Join-Path $accioRoot 'pre-install'
    foreach ($root in @($accioRoot, $installRoot)) {
        if (Test-Path -LiteralPath $root) {
            $item = Get-Item -LiteralPath $root -Force -ErrorAction Stop
            if ($item.Attributes.ToString() -match 'ReparsePoint') {
                throw "Refusing linked Accio runtime discovery root: $root"
            }
        }
    }
    if (-not (Test-Path -LiteralPath $installRoot -PathType Container)) { return }
    # Inspect every retained runtime generation, not just today's hash. Do not
    # recurse into accounts, conversations, plugin contents, or unrelated apps.
    foreach ($generation in Get-ChildItem -LiteralPath $installRoot -Directory -Force -ErrorAction Stop) {
        if ($generation.Attributes.ToString() -match 'ReparsePoint') {
            throw "Refusing linked Accio runtime generation: $($generation.FullName)"
        }
        $prefix = Join-Path $generation.FullName 'node'
        if (Test-Path -LiteralPath $prefix -PathType Container) {
            if ((Get-Item -LiteralPath $prefix -Force).Attributes.ToString() -match 'ReparsePoint') {
                throw "Refusing linked Accio npm prefix: $prefix"
            }
            $prefix
        }
    }
}
