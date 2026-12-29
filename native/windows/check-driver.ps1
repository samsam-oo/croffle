#Requires -Version 7.3
# The app includes Cua Driver with the signature of its maker. It must never
# be signed again, not even with croffle's own certificate.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
$signature = Get-AuthenticodeSignature -LiteralPath $Path
if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or
    $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -cne 'Cua AI, Inc.') {
    throw "Not signed by Cua AI, Inc., or changed after signing: $Path ($($signature.Status))"
}
