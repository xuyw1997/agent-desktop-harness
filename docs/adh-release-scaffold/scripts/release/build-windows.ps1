param(
  [string]$ArtifactPath = "dist/release/github/adh-0.1.0-windows-x64/adh.exe"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $ArtifactPath)) {
  Write-Error @"
Missing Windows artifact: $ArtifactPath

Replace this scaffold script with the real .NET/Rust build, or pass -ArtifactPath
to an existing adh.exe while wiring the release flow.
"@
}

Write-Host "Windows artifact ready: $ArtifactPath"

