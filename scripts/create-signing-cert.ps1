#requires -Version 5.1
<#
.SYNOPSIS
    Creates (or reuses) the dedicated local self-signed code-signing certificate
    for Wallpaper AI and trusts it for the current Windows user.

.DESCRIPTION
    Creates a self-signed RSA code-signing certificate in Cert:\CurrentUser\My
    with:
      - Subject            CN=Wallpaper AI, O=Wallpaper AI (configurable)
      - RSA 3072 + SHA-256
      - KeyUsage           DigitalSignature (critical)
      - EKU                Code Signing (1.3.6.1.5.5.7.3.3)
      - BasicConstraints   absent (end-entity / leaf certificate)
      - Validity           ~5 years (configurable)
      - Private key        non-exportable, stays in Cert:\CurrentUser\My

    Why no CA=true BasicConstraints: a self-signed certificate placed in
    Cert:\CurrentUser\Root is already treated as a trust anchor by Windows, so
    no CA flag is needed. Adding BasicConstraints CA=true to the certificate
    that signs the files makes Authenticode verification fail with
    TRUST_E_BASIC_CONSTRAINTS (0x80096019), and Get-AuthenticodeSignature
    reports UnknownError. Windows' own WDK test certificate has no
    BasicConstraints either, only KeyUsage + Code Signing EKU.

    The public certificate is exported as DER to
    build\signing\WallpaperAI-CodeSigning.cer (build\ is git-ignored) and
    imported into Cert:\CurrentUser\Root and Cert:\CurrentUser\TrustedPublisher
    so Authenticode signatures made with this certificate validate as "Valid"
    on this PC for the current user. No administrator rights are required.

    This is a LOCAL development / distribution certificate. It is not a
    publicly trusted commercial Authenticode certificate; see docs\SIGNING.md
    for details and for using a real certificate in public releases.

    The script is idempotent: an existing valid matching certificate with a
    private key is reused unless -Force is specified.

.PARAMETER Subject
    Certificate subject DN. Default: 'CN=Wallpaper AI, O=Wallpaper AI'.

.PARAMETER FriendlyName
    Friendly name shown in certmgr. Default: 'Wallpaper AI Code Signing'.

.PARAMETER Years
    Validity period in years from now. Default: 5 (allowed: 1..20).

.PARAMETER KeyLength
    RSA key length in bits. Default: 3072 (allowed: 2048, 3072, 4096).

.PARAMETER CerOut
    Path of the exported public certificate (.cer, DER). Default:
    <repo>\build\signing\WallpaperAI-CodeSigning.cer.

.PARAMETER Force
    Replace an existing certificate for the same subject (removes it from
    CurrentUser\My, Root and TrustedPublisher) and create a fresh one.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\create-signing-cert.ps1

.EXAMPLE
    .\scripts\create-signing-cert.ps1 -Force -Years 5
#>
[CmdletBinding()]
param(
    [string]$Subject = 'CN=Wallpaper AI, O=Wallpaper AI',
    [string]$FriendlyName = 'Wallpaper AI Code Signing',
    [ValidateRange(1, 20)]
    [int]$Years = 5,
    [ValidateSet(2048, 3072, 4096)]
    [int]$KeyLength = 3072,
    [Alias('CerPath')]
    [string]$CerOut,
    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($CerOut)) {
    $CerOut = Join-Path $RepoRoot 'build\signing\WallpaperAI-CodeSigning.cer'
} else {
    $CerOut = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($CerOut)
}

$CodeSigningEkuOid = '1.3.6.1.5.5.7.3.3'
$CodeSigningEkuFriendlyName = 'Code Signing'

function Normalize-DnPart {
    param([string]$Part)
    $p = $Part.Trim()
    if ($p -match '^([^=]+?)\s*=\s*(.*)$') {
        return ($Matches[1].Trim() + '=' + $Matches[2].Trim())
    }
    return $p
}

function ConvertTo-DnParts {
    param([string]$Dn)
    $parts = New-Object System.Collections.Generic.List[string]
    if ([string]::IsNullOrWhiteSpace($Dn)) { return @() }
    $sb = New-Object System.Text.StringBuilder
    $inQuotes = $false
    $escaped = $false
    foreach ($ch in $Dn.ToCharArray()) {
        if ($escaped) {
            [void]$sb.Append($ch)
            $escaped = $false
            continue
        }
        if ($ch -eq '\') {
            $escaped = $true
            [void]$sb.Append($ch)
            continue
        }
        if ($ch -eq '"') {
            $inQuotes = -not $inQuotes
            continue
        }
        if ($ch -eq ',' -and -not $inQuotes) {
            $p = Normalize-DnPart $sb.ToString()
            if ($p.Length -gt 0) { $parts.Add($p) }
            [void]$sb.Clear()
            continue
        }
        [void]$sb.Append($ch)
    }
    $p = Normalize-DnPart $sb.ToString()
    if ($p.Length -gt 0) { $parts.Add($p) }
    return @($parts.ToArray())
}

function Test-DnEquals {
    param([string]$Left, [string]$Right)
    $a = @(ConvertTo-DnParts $Left | Sort-Object)
    $b = @(ConvertTo-DnParts $Right | Sort-Object)
    if ($a.Count -ne $b.Count) { return $false }
    for ($i = 0; $i -lt $a.Count; $i++) {
        if ($a[$i] -ine $b[$i]) { return $false }
    }
    return $true
}

function Get-CodeSigningEkuState {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    $ekuExt = $null
    foreach ($ext in $Cert.Extensions) {
        if ($ext.Oid.Value -eq '2.5.29.37') { $ekuExt = $ext; break }
    }
    if ($null -eq $ekuExt) { return 'Absent' }
    $asn = New-Object System.Security.Cryptography.AsnEncodedData($ekuExt.Oid, $ekuExt.RawData)
    $eku = New-Object System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension($asn, $false)
    foreach ($oid in $eku.EnhancedKeyUsages) {
        if ($oid.Value -eq $CodeSigningEkuOid) { return 'Present' }
    }
    return 'Other'
}

function Test-IsCaCert {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    $bcExt = $null
    foreach ($ext in $Cert.Extensions) {
        if ($ext.Oid.Value -eq '2.5.29.19') { $bcExt = $ext; break }
    }
    if ($null -eq $bcExt) { return $false }
    try {
        $asn = New-Object System.Security.Cryptography.AsnEncodedData($bcExt.Oid, $bcExt.RawData)
        $bc = New-Object System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension($asn, $bcExt.Critical)
        return [bool]$bc.CertificateAuthority
    } catch {
        return $false
    }
}

function Get-CertSummaryLines {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    $lines = New-Object System.Collections.Generic.List[string]
    $keyDesc = 'unknown'
    try {
        $rsa = [System.Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPublicKey($Cert)
        if ($null -ne $rsa) {
            $keyDesc = ("RSA {0}" -f $rsa.KeySize)
            $rsa.Dispose()
        }
    } catch { }
    $sigAlg = ''
    try { $sigAlg = [string]$Cert.SignatureAlgorithm.FriendlyName } catch { }

    $basic = 'not present (end-entity leaf certificate)'
    $bcExt = $null
    foreach ($ext in $Cert.Extensions) { if ($ext.Oid.Value -eq '2.5.29.19') { $bcExt = $ext; break } }
    if ($null -ne $bcExt) {
        try {
            $asn = New-Object System.Security.Cryptography.AsnEncodedData($bcExt.Oid, $bcExt.RawData)
            $bc = New-Object System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension($asn, $bcExt.Critical)
            if ($bc.CertificateAuthority) {
                $basic = ("CA=True, critical={0} (WARNING: CA=true breaks Authenticode verification)" -f $bc.Critical)
            } else {
                $basic = ("CA=False, critical={0}" -f $bc.Critical)
            }
        } catch {
            $basic = [string]$bcExt.Format($false)
        }
    }

    $ku = 'not present'
    $kuExt = $null
    foreach ($ext in $Cert.Extensions) { if ($ext.Oid.Value -eq '2.5.29.15') { $kuExt = $ext; break } }
    if ($null -ne $kuExt) {
        try {
            $asn = New-Object System.Security.Cryptography.AsnEncodedData($kuExt.Oid, $kuExt.RawData)
            $kue = New-Object System.Security.Cryptography.X509Certificates.X509KeyUsageExtension($asn, $kuExt.Critical)
            $ku = ("{0} (critical={1})" -f $kue.KeyUsages, $kue.Critical)
        } catch {
            $ku = [string]$kuExt.Format($false)
        }
    }

    $eku = 'not present'
    $ekuState = Get-CodeSigningEkuState -Cert $Cert
    if ($ekuState -eq 'Present') { $eku = ("{0} ({1})" -f $CodeSigningEkuFriendlyName, $CodeSigningEkuOid) }
    elseif ($ekuState -eq 'Other') { $eku = 'present, but Code Signing EKU is missing' }

    $lines.Add(("Key:               {0}; signature {1}" -f $keyDesc, $sigAlg))
    $lines.Add(("BasicConstraints:  {0}" -f $basic))
    $lines.Add(("KeyUsage:          {0}" -f $ku))
    $lines.Add(("EnhancedKeyUsage:  {0}" -f $eku))
    return @($lines.ToArray())
}

function Test-CertChain {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    $chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
    # A locally trusted self-signed certificate has no CRL/OCSP endpoint; skip
    # revocation checks so the only thing measured here is trust + validity.
    $chain.ChainPolicy.RevocationMode = [System.Security.Cryptography.X509Certificates.X509RevocationMode]::NoCheck
    $chain.ChainPolicy.VerificationFlags = [System.Security.Cryptography.X509Certificates.X509VerificationFlags]::NoFlag
    $built = $false
    try {
        $built = $chain.Build($Cert)
        $statuses = @()
        foreach ($s in $chain.ChainStatus) {
            $statuses += ("{0}: {1}" -f $s.Status, ([string]$s.StatusInformation).Trim())
        }
        $elements = @()
        foreach ($e in $chain.ChainElements) {
            $elements += ("{0} [{1}]" -f $e.Certificate.Subject, $e.Certificate.Thumbprint)
        }
        return [pscustomobject]@{
            Ok         = ($built -and $statuses.Count -eq 0)
            Built      = $built
            Statuses   = @($statuses)
            Chain      = @($elements)
        }
    } finally {
        $chain.Reset()
    }
}

function Get-UserStoreCert {
    param(
        [ValidateSet('My', 'Root', 'TrustedPublisher')]
        [string]$StoreName,
        [string]$Thumbprint
    )
    $store = New-Object System.Security.Cryptography.X509Certificates.X509Store($StoreName, [System.Security.Cryptography.X509Certificates.StoreLocation]::CurrentUser)
    try {
        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadOnly)
        foreach ($c in $store.Certificates) {
            if ($c.Thumbprint -eq $Thumbprint) { return $c }
        }
        return $null
    } finally {
        $store.Close()
    }
}

# Use certutil for writing to CurrentUser\Root / TrustedPublisher. The
# X509Store.Add() API can block on a hidden confirmation dialog in
# non-interactive sessions, while certutil -user -addstore completes without
# administrator rights and without any UI.
function Invoke-CertUtil {
    param([string[]]$Arguments)
    $exe = Join-Path $env:SystemRoot 'System32\certutil.exe'
    if (-not (Test-Path -LiteralPath $exe)) { $exe = 'certutil.exe' }
    $prev = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $out = @(& $exe @Arguments 2>&1 | ForEach-Object { [string]$_ })
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prev
    }
    return [pscustomobject]@{
        ExitCode = $code
        Output   = (($out -join "`n").Trim())
    }
}

function Add-CertToUserStore {
    param(
        [System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert,
        [ValidateSet('Root', 'TrustedPublisher')]
        [string]$StoreName,
        [string]$PublicCerPath
    )
    if ($null -ne (Get-UserStoreCert -StoreName $StoreName -Thumbprint $Cert.Thumbprint)) { return $false }
    $res = Invoke-CertUtil -Arguments @('-user', '-addstore', $StoreName, $PublicCerPath)
    if ($res.ExitCode -ne 0 -or $null -eq (Get-UserStoreCert -StoreName $StoreName -Thumbprint $Cert.Thumbprint)) {
        $detail = if ($res.Output) { $res.Output } else { "certutil exited with code $($res.ExitCode)" }
        throw ("Failed to trust certificate $($Cert.Thumbprint) in Cert:\CurrentUser\$StoreName`: $detail`n" +
               "The certificate is in Cert:\CurrentUser\My and its public part was exported to:`n  $PublicCerPath`n" +
               "Trusting it is required so Windows reports Authenticode signatures as Valid on this PC.`n" +
               "No administrator rights are needed for CurrentUser stores. Try importing it manually:`n" +
               "  certutil -user -addstore $StoreName `"$PublicCerPath`"`n" +
               "or open certmgr.msc -> Current User -> Trusted Root Certification Authorities (or Trusted Publishers) -> Certificates -> Import.`n" +
               "Then re-run this script (it will reuse the existing certificate).")
    }
    return $true
}

function Remove-CertsFromUserStore {
    param(
        [ValidateSet('My', 'Root', 'TrustedPublisher')]
        [string]$StoreName,
        [string]$SubjectDn,
        [string[]]$Thumbprints = @()
    )
    $matches = @()
    $store = New-Object System.Security.Cryptography.X509Certificates.X509Store($StoreName, [System.Security.Cryptography.X509Certificates.StoreLocation]::CurrentUser)
    try {
        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadOnly)
        foreach ($c in $store.Certificates) {
            $hit = $false
            foreach ($tp in $Thumbprints) { if ($c.Thumbprint -eq $tp) { $hit = $true; break } }
            if (-not $hit -and (Test-DnEquals $c.Subject $SubjectDn)) { $hit = $true }
            if ($hit) { $matches += $c }
        }
    } catch {
        Write-Warning ("Could not enumerate Cert:\CurrentUser\$StoreName`: $($_.Exception.Message)")
    } finally {
        $store.Close()
    }
    $removed = New-Object System.Collections.Generic.List[string]
    foreach ($c in $matches) {
        $tp = $c.Thumbprint
        if ($StoreName -eq 'My') {
            try {
                $rw = New-Object System.Security.Cryptography.X509Certificates.X509Store('My', [System.Security.Cryptography.X509Certificates.StoreLocation]::CurrentUser)
                try {
                    $rw.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
                    $rw.Remove($c)
                } finally {
                    $rw.Close()
                }
                $removed.Add($tp)
            } catch {
                Write-Warning ("Could not remove certificate $tp from Cert:\CurrentUser\My`: $($_.Exception.Message)")
            }
        } else {
            $res = Invoke-CertUtil -Arguments @('-user', '-delstore', $StoreName, $tp)
            if ($res.ExitCode -eq 0 -and $null -eq (Get-UserStoreCert -StoreName $StoreName -Thumbprint $tp)) {
                $removed.Add($tp)
            } else {
                Write-Warning ("Could not remove certificate $tp from Cert:\CurrentUser\$StoreName`: $($res.Output)")
            }
        }
    }
    return @($removed.ToArray())
}

try {
    $now = Get-Date

    # Validate the subject can be parsed before touching any certificate store.
    $subjectParts = @(ConvertTo-DnParts $Subject)
    if ($subjectParts.Count -eq 0) { throw "Subject must not be empty (example: 'CN=Wallpaper AI, O=Wallpaper AI')." }

    $existing = @()
    $matchingButUnusable = @()
    if (-not $Force) {
        $matching = @(Get-ChildItem -Path Cert:\CurrentUser\My | Where-Object { Test-DnEquals $_.Subject $Subject })
        $existing = @($matching | Where-Object {
            $_.HasPrivateKey -and
            ((Get-CodeSigningEkuState -Cert $_) -eq 'Present') -and
            (-not (Test-IsCaCert -Cert $_)) -and
            ($_.NotBefore -le $now.AddMinutes(5)) -and
            ($_.NotAfter -gt $now)
        } | Sort-Object NotAfter -Descending)
        if ($existing.Count -eq 0 -and $matching.Count -gt 0) {
            $reasons = New-Object System.Collections.Generic.List[string]
            foreach ($m in $matching) {
                $why = @()
                if (-not $m.HasPrivateKey) { $why += 'no private key' }
                if ((Get-CodeSigningEkuState -Cert $m) -ne 'Present') { $why += 'missing Code Signing EKU' }
                if (Test-IsCaCert -Cert $m) { $why += 'BasicConstraints CA=true (not usable for Authenticode)' }
                if ($m.NotAfter -le $now) { $why += 'expired' }
                $reasons.Add(("{0} [{1}]" -f $m.Thumbprint, ($(if ($why.Count -gt 0) { $why -join ', ' } else { 'not currently valid' }))))
            }
            throw ("Found certificate(s) for subject '$Subject' in Cert:\CurrentUser\My, but none is a usable code-signing certificate:`n  " +
                   ($reasons -join "`n  ") + "`nRe-run this script with -Force to replace them with a fresh certificate.")
        }
    }

    $cert = $null
    $created = $false
    if ($existing.Count -gt 0) {
        $cert = $existing[0]
        Write-Host ("Reusing existing code-signing certificate {0}" -f $cert.Thumbprint) -ForegroundColor Cyan
        if ($existing.Count -gt 1) {
            Write-Host ("  ({0} matching certificates exist; using the one valid longest. Use -Force to replace them.)" -f $existing.Count) -ForegroundColor DarkGray
        }
    } else {
        if ($Force) {
            $oldCerts = @(Get-ChildItem -Path Cert:\CurrentUser\My | Where-Object { Test-DnEquals $_.Subject $Subject })
            $oldThumbs = @()
            foreach ($c in $oldCerts) { $oldThumbs += $c.Thumbprint }
            # Remove old certs from trust stores first so a stale certificate does
            # not keep validating, then delete them from the personal store.
            [void](Remove-CertsFromUserStore -StoreName 'Root' -SubjectDn $Subject -Thumbprints $oldThumbs)
            [void](Remove-CertsFromUserStore -StoreName 'TrustedPublisher' -SubjectDn $Subject -Thumbprints $oldThumbs)
            foreach ($c in $oldCerts) {
                try {
                    $store = New-Object System.Security.Cryptography.X509Certificates.X509Store('My', [System.Security.Cryptography.X509Certificates.StoreLocation]::CurrentUser)
                    try {
                        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
                        $store.Remove($c)
                    } finally {
                        $store.Close()
                    }
                    Write-Host ("Removed existing certificate {0} (-Force)" -f $c.Thumbprint) -ForegroundColor DarkGray
                } catch {
                    throw ("Could not remove existing certificate {0} from Cert:\CurrentUser\My`: {1}" -f $c.Thumbprint, $_.Exception.Message)
                }
            }
        }

        Write-Host ("Creating self-signed code-signing certificate '{0}' (RSA {1}, SHA-256, {2} year(s))..." -f $Subject, $KeyLength, $Years) -ForegroundColor Cyan
        $notBefore = $now.AddMinutes(-5)
        $notAfter = $now.AddYears($Years)
        # -Type CodeSigningCert creates an end-entity leaf certificate with:
        #   KeyUsage = DigitalSignature (critical),
        #   EKU      = Code Signing (1.3.6.1.5.5.7.3.3),
        #   no BasicConstraints (CA=true would make Authenticode reject it with
        #   TRUST_E_BASIC_CONSTRAINTS 0x80096019).
        $cert = New-SelfSignedCertificate `
            -Type CodeSigningCert `
            -Subject $Subject `
            -FriendlyName $FriendlyName `
            -KeyAlgorithm RSA `
            -KeyLength $KeyLength `
            -HashAlgorithm SHA256 `
            -KeyUsageProperty Sign `
            -KeyExportPolicy NonExportable `
            -Provider 'Microsoft Software Key Storage Provider' `
            -NotBefore $notBefore `
            -NotAfter $notAfter `
            -CertStoreLocation Cert:\CurrentUser\My
        $created = $true

        if ($null -eq $cert -or -not $cert.HasPrivateKey) {
            throw 'New-SelfSignedCertificate did not return a certificate with a private key.'
        }
        if ((Get-CodeSigningEkuState -Cert $cert) -ne 'Present') {
            throw 'The newly created certificate is missing the Code Signing EKU (1.3.6.1.5.5.7.3.3).'
        }
        if (Test-IsCaCert -Cert $cert) {
            throw 'The newly created certificate has BasicConstraints CA=true, which breaks Authenticode verification.'
        }
    }

    # Export the public certificate (DER) to the git-ignored build\ directory.
    $cerDir = Split-Path -Parent $CerOut
    if ($cerDir -and -not (Test-Path -LiteralPath $cerDir)) {
        New-Item -ItemType Directory -Force -Path $cerDir | Out-Null
    }
    [System.IO.File]::WriteAllBytes($CerOut, $cert.RawData)

    # Trust for the current user (Root = chain trust, TrustedPublisher = publisher trust).
    $rootAdded = Add-CertToUserStore -Cert $cert -StoreName 'Root' -PublicCerPath $CerOut
    $pubAdded = Add-CertToUserStore -Cert $cert -StoreName 'TrustedPublisher' -PublicCerPath $CerOut

    $rootCert = Get-UserStoreCert -StoreName 'Root' -Thumbprint $cert.Thumbprint
    $pubCert = Get-UserStoreCert -StoreName 'TrustedPublisher' -Thumbprint $cert.Thumbprint
    if ($null -eq $rootCert) { throw "Certificate $($cert.Thumbprint) is not present in Cert:\CurrentUser\Root after import." }
    if ($null -eq $pubCert) { throw "Certificate $($cert.Thumbprint) is not present in Cert:\CurrentUser\TrustedPublisher after import." }

    $chainInfo = Test-CertChain -Cert $cert
    if (-not $chainInfo.Ok) {
        $detail = if ($chainInfo.Statuses.Count -gt 0) { $chainInfo.Statuses -join '; ' } else { 'chain build returned false' }
        throw ("Certificate chain verification failed after trusting the certificate: $detail.`n" +
               "Ensure $CerOut is imported in Cert:\CurrentUser\Root (certutil -user -addstore Root `"$CerOut`") and re-run.")
    }

    Write-Host ''
    Write-Host 'Code-signing certificate ready' -ForegroundColor Green
    Write-Host ("  Subject:        {0}" -f $cert.Subject)
    Write-Host ("  Friendly name:  {0}" -f $cert.FriendlyName)
    Write-Host ("  Thumbprint:     {0}" -f $cert.Thumbprint)
    Write-Host ("  Serial number:  {0}" -f $cert.SerialNumber)
    Write-Host ("  Valid from:     {0}" -f $cert.NotBefore.ToString('yyyy-MM-dd HH:mm:ss'))
    Write-Host ("  Valid until:    {0}" -f $cert.NotAfter.ToString('yyyy-MM-dd HH:mm:ss'))
    Write-Host ("  Status:         {0}" -f $(if ($created) { 'newly created' } else { 'reused existing certificate' }))
    foreach ($line in (Get-CertSummaryLines -Cert $cert)) { Write-Host ("  {0}" -f $line) }
    Write-Host ("  Private key:    Cert:\CurrentUser\My (HasPrivateKey={0}, non-exportable)" -f $cert.HasPrivateKey)
    Write-Host ("  Root trust:     Cert:\CurrentUser\Root ({0})" -f $(if ($rootAdded) { 'imported now' } else { 'already present' }))
    Write-Host ("  Publisher trust:Cert:\CurrentUser\TrustedPublisher ({0})" -f $(if ($pubAdded) { 'imported now' } else { 'already present' }))
    Write-Host ("  Chain status:   trusted (X509Chain.Build=True, no chain status flags)")
    Write-Host ("  Public cert:    {0}" -f $CerOut)
    Write-Host ''
    Write-Host 'This is a LOCAL self-signed certificate: signatures validate only on PCs/user accounts' -ForegroundColor Yellow
    Write-Host 'where this public certificate is trusted. For public distribution use a commercial' -ForegroundColor Yellow
    Write-Host 'Authenticode certificate (see docs\SIGNING.md). Never commit private keys or PFX files.' -ForegroundColor Yellow
    exit 0
} catch {
    Write-Host ''
    Write-Host ("[error] {0}" -f $_.Exception.Message) -ForegroundColor Red
    exit 1
}
