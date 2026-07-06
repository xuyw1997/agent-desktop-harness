param(
  [string]$ArtifactPath = "dist/release/github/adh-0.1.0-windows-x64/adh.exe",
  [string]$CertificatePath = $env:ADH_WINDOWS_SIGN_CERT_PATH,
  [string]$CertificatePassword = $env:ADH_WINDOWS_SIGN_CERT_PASSWORD
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $ArtifactPath)) {
  Write-Error "Windows artifact not found: $ArtifactPath"
}

if (-not $CertificatePath) {
  Write-Warning "Skipping Authenticode signing: ADH_WINDOWS_SIGN_CERT_PATH is not set."
  exit 0
}

if (-not (Test-Path $CertificatePath)) {
  Write-Error "Certificate not found: $CertificatePath"
}

$securePassword = ConvertTo-SecureString $CertificatePassword -AsPlainText -Force
$cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2(
  $CertificatePath,
  $securePassword
)

Set-AuthenticodeSignature -FilePath $ArtifactPath -Certificate $cert -TimestampServer "http://timestamp.digicert.com"
Write-Host "Windows signing complete: $ArtifactPath"

