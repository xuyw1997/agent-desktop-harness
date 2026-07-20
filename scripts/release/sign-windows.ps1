[CmdletBinding()]
param(
    [string]$PayloadRoot,
    [string]$CertificatePath = $env:ADH_WINDOWS_SIGN_CERT_PATH,
    [string]$CertificatePassword = $env:ADH_WINDOWS_SIGN_CERT_PASSWORD,
    [string]$CertificateThumbprint = $env:ADH_WINDOWS_SIGN_CERT_THUMBPRINT,
    [string]$TimestampUrl = $env:ADH_WINDOWS_TIMESTAMP_URL
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not $PayloadRoot) { $PayloadRoot = Join-Path $RepoRoot "dist\release\windows\x64" }
if (-not $TimestampUrl) { throw "ADH_WINDOWS_TIMESTAMP_URL is required; release signing cannot omit a timestamp" }
if (-not $CertificatePath -and -not $CertificateThumbprint) {
    throw "configure ADH_WINDOWS_SIGN_CERT_PATH or ADH_WINDOWS_SIGN_CERT_THUMBPRINT"
}
if ($CertificatePath -and -not (Test-Path -LiteralPath $CertificatePath)) {
    throw "signing certificate is missing: $CertificatePath"
}
$SignTool = Get-ChildItem -LiteralPath "C:\Program Files (x86)\Windows Kits\10\bin" -Filter signtool.exe -Recurse -File | Where-Object { $_.FullName -match '\\x64\\signtool\.exe$' } | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
if (-not $SignTool) { throw "Windows SDK x64 signtool.exe is required" }

$Binaries = @("adh.exe", "adhd.exe", "adh-windows-driver.exe", "adh-python-worker.exe")
foreach ($name in $Binaries) {
    $path = Join-Path $PayloadRoot $name
    if (-not (Test-Path -LiteralPath $path)) { throw "signing input is missing: $path" }
    $arguments = @("sign", "/fd", "SHA256", "/td", "SHA256", "/tr", $TimestampUrl)
    if ($CertificatePath) {
        $arguments += @("/f", $CertificatePath)
        if ($CertificatePassword) { $arguments += @("/p", $CertificatePassword) }
    } else {
        $arguments += @("/sha1", $CertificateThumbprint)
    }
    $arguments += $path
    & $SignTool @arguments
    if ($LASTEXITCODE -ne 0) { throw "Authenticode signing failed for $name" }
    & $SignTool verify /pa /all $path
    if ($LASTEXITCODE -ne 0) { throw "Authenticode verification failed for $name" }
}

[ordered]@{ ok = $true; signed = $Binaries; timestamp_url = $TimestampUrl } | ConvertTo-Json
