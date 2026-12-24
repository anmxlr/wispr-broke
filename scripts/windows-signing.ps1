# Sign only on explicit request. Key material stays in the Windows certificate
# store or its hardware provider. Never stage a PFX alongside a release.
function Assert-WindowsSignature {
    param([string] $Path, [string] $Thumbprint)
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid' -or
        $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or
        !$signature.TimeStamperCertificate) {
        throw "Expected a trusted, timestamped signature from the selected publisher on $Path."
    }
}

function Add-WindowsSignature {
    param([string] $Path, [string] $Thumbprint, [string] $SignTool, [string] $TimestampUrl)
    if ($Thumbprint -notmatch '^[0-9a-f]{40}$') { throw 'Provide a 40-character code signing certificate thumbprint.' }
    $timestamp = [uri]$TimestampUrl
    if (!$timestamp.IsAbsoluteUri -or $timestamp.Scheme -ne 'https' -or $timestamp.UserInfo) {
        throw 'Provide an HTTPS RFC 3161 timestamp URL without embedded credentials.'
    }
    $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
        Where-Object { $_.Thumbprint -eq $Thumbprint -and $_.HasPrivateKey }
    if (!$cert) { throw 'The selected signing certificate and private key are unavailable in CurrentUser\My.' }
    # /sha1 selects the certificate by thumbprint. Both digests use SHA-256.
    Invoke-CheckedCommand $SignTool @('sign','/sha1',$Thumbprint,'/fd','SHA256','/tr',$TimestampUrl,'/td','SHA256',$Path)
    Invoke-CheckedCommand $SignTool @('verify','/pa','/all','/v',$Path)
    Assert-WindowsSignature $Path $Thumbprint
}
