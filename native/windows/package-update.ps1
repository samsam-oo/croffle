# Run only after Authenticode signing, with a separate Tauri signing key.
# Nothing is uploaded. The final setup executable itself is the update.
#Requires -Version 7.0
param(
    [Parameter(Mandatory)][string] $Thumbprint,
    [Parameter(Mandatory)][string] $Installer
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$env:CROFFLE_UPDATER_ENDPOINT -or !$env:CROFFLE_UPDATER_PUBKEY) {
    throw 'Keep the build-time CROFFLE_UPDATER_ENDPOINT and CROFFLE_UPDATER_PUBKEY set.'
}

$file = Get-Item -LiteralPath $Installer
# Keep exactly the file we verify open through both signing and packaging.
$lock = $file.OpenRead()
try {
    if ($lock.Length -eq 0 -or $lock.Length -gt 512MB) {
        throw 'Invalid setup size (maximum 512 MiB).'
    }
    & "$PSScriptRoot/sign.ps1" -VerifyOnly -Thumbprint $Thumbprint -Path $file.FullName
    $info = $file.VersionInfo
    $version = $info.ProductVersion
    if ($info.ProductName -cne 'Croffle' -or $version -cnotmatch '^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}$' -or
        $file.Name -cne "Croffle_${version}_x64-setup.exe") {
        throw 'Expected a signed Croffle_X.Y.Z_x64-setup.exe matching its embedded product version.'
    }

    & cargo tauri signer sign --app-version $version $file.FullName
    if ($LASTEXITCODE -ne 0) { throw 'Tauri update signing failed.' }
    $lines = & node "$PSScriptRoot/feed.mjs" $version $file.FullName
    if ($LASTEXITCODE -ne 0) { throw 'Windows update feed generation failed.' }
    $feed = Join-Path $file.DirectoryName 'windows.json'
    [IO.File]::WriteAllLines($feed, [string[]] $lines, [Text.UTF8Encoding]::new($false))
    Write-Host "Windows update ${version}: $($file.Name), $($file.Name).sig and $feed"
} finally {
    $lock.Dispose()
}
