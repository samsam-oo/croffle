#Requires -Version 7.3
# Run on a trusted Windows x64 builder. Omit -Thumbprint for development;
# a signing request is never retried without a certificate.
[CmdletBinding()]
param(
    [ValidatePattern('\A[0-9a-fA-F]{40}\z')][string]$Thumbprint,
    [ValidatePattern('\A(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\z')][string]$Version
)
$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$options = @('--target', $target, '--config', 'tauri.node.conf.json',
    '--config', 'tauri.node.windows.conf.json', '--bundles', 'msi,nsis')
$overlay = @{}
if ($Version) { $overlay.version = $Version }
$receipt = $null
Push-Location "$PSScriptRoot/.."
try {
    if ($PSBoundParameters.ContainsKey('Thumbprint')) {
        $certificate = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Where-Object Thumbprint -EQ $Thumbprint
        if (!$certificate.HasPrivateKey) {
            throw 'The selected code signing key is unavailable.'
        }
        if ($env:TAURI_SKIP_SIDECAR_SIGNATURE_CHECK) { throw 'Sidecar signing cannot be disabled.' }
        $receipt = New-TemporaryFile
        $overlay.bundle = @{ windows = @{ signCommand = @{
            cmd = "$PSHOME/pwsh.exe"
            args = @('-NoProfile', '-NonInteractive', '-File', "$PSScriptRoot/sign.ps1",
                '-Thumbprint', $Thumbprint, '-Receipt', $receipt.FullName, '-Path', '%1')
        } } }
    } else {
        $options += '--no-sign'
    }
    if ($overlay.Count) { $options += @('--config', ($overlay | ConvertTo-Json -Depth 6 -Compress)) }
    & cargo tauri build @options -- --locked
    if ($LASTEXITCODE -ne 0) { throw 'Tauri packaging failed.' }
    # Tauri signs a resource in place when it finds no valid signature on it.
    & "$PSScriptRoot/check-driver.ps1" -Path 'binaries/cua-driver.exe'

    if ($receipt) {
        $verified = Get-Content -LiteralPath $receipt.FullName
        foreach ($pattern in 'croffle-native.exe', "croffle-node-$target.exe", '*.msi', '*-setup.exe') {
            $expected = if ($pattern -eq 'croffle-native.exe') { 2 } else { 1 }
            if (@($verified -like $pattern).Count -ne $expected) {
                throw "Missing or unexpected verified signing steps for $pattern. Do not distribute this build."
            }
        }
    }
} finally {
    if ($receipt) { Remove-Item -LiteralPath $receipt.FullName }
    Pop-Location
}
