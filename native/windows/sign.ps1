#Requires -Version 7.3
# Tauri calls this on the patched program before *each* installer is built,
# then restores an unsigned binary in target/. Verify while we have the bytes
# actually going into the installer, not that development copy.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-fA-F]{40}\z')][string]$Thumbprint,
    [Parameter(Mandatory)][string]$Path,
    [switch]$VerifyOnly,
    [string]$Receipt
)
$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Path
if (!$VerifyOnly) {
    $windows = (Get-Content -LiteralPath "$PSScriptRoot/../tauri.windows.conf.json" -Raw | ConvertFrom-Json).bundle.windows
    if (!$windows.tsp -or $windows.digestAlgorithm -ne 'sha256' -or !$windows.timestampUrl) {
        throw 'Windows signing requires SHA-256 and an RFC 3161 timestamp server.'
    }
    # /sha1 selects the certificate in CurrentUser\My; both digests are SHA-256.
    & signtool.exe sign /s My /sha1 $Thumbprint /fd SHA256 /tr $windows.timestampUrl /td SHA256 $file.FullName
    if ($LASTEXITCODE -ne 0) { throw "Signing or timestamping failed: $file" }
}

# /tw reports a missing timestamp as a warning. Reject warnings as well as
# failures, and check the embedded signer independently of chain trust.
& signtool.exe verify /pa /all /tw $file.FullName
if ($LASTEXITCODE -ne 0) { throw "Authenticode verification failed: $file" }
$signature = Get-AuthenticodeSignature -LiteralPath $file.FullName
if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or
    $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or !$signature.TimeStamperCertificate) {
    throw "Missing timestamp or unexpected Authenticode signer: $file"
}
if (!$VerifyOnly -and $Receipt) {
    Add-Content -LiteralPath $Receipt -Value $file.Name
}
