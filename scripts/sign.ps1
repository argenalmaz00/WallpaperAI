#requires -Version 5.1
<#
.SYNOPSIS
    Authenticode-signs and verifies Wallpaper AI executables and the installer.

.DESCRIPTION
    Signs files with signtool.exe (/fd sha256, RFC 3161 timestamp by default),
    then verifies each signed file with Get-AuthenticodeSignature (Status must
    be Valid), an X509Chain trust check and "signtool verify /pa".

    Certificate resolution order:
      1. -PfxPath (password from -PfxPassword or WALLPAPERAI_SIGN_PFX_PASSWORD)
      2. -Thumbprint or env WALLPAPERAI_SIGN_THUMBPRINT (Cert:\CurrentUser\My)
      3. env WALLPAPERAI_SIGN_PFX (password from WALLPAPERAI_SIGN_PFX_PASSWORD)
      4. local certificate in Cert:\CurrentUser\My matching -Subject
         (default 'CN=Wallpaper AI', or env WALLPAPERAI_SIGN_SUBJECT) with a
         private key, Code Signing EKU, not expired and not CA=true.
    If none is found the script fails with guidance. Run
    scripts\create-signing-cert.ps1 to create/trust a local code-signing
    certificate (see docs\SIGNING.md).

    signtool.exe lookup: env SIGNTOOL_EXE, else newest
    <Program Files (x86)>\Windows Kits\10\bin\<version>\x64\signtool.exe,
    else signtool.exe from PATH.

    Timestamping: uses /tr <TimestampUrl> /td sha256. If timestamping fails
    or times out and -RequireTimestamp is not set, the script warns and retries
    the file without a timestamp. -NoTimestamp skips timestamping entirely.

    Default targets (no -Paths/-Dist/-Installer): the staged executables under
    dist\WallpaperAI (WallpaperAI.exe, WallpaperAIService.exe,
    WallpaperAIUserAgent.exe, WallpaperAIInferenceWorker.exe, tools\wai-cli.exe
    if present) plus dist\WallpaperAI-Setup.exe if present.

.PARAMETER Paths
    Explicit file path(s) to sign/verify. Missing files are skipped with a
    warning unless -StrictPaths is given.

.PARAMETER Dist
    Sign/verify the staged dist\WallpaperAI executables (not the installer
    unless -IncludeInstaller is also given).

.PARAMETER Installer
    Sign/verify only dist\WallpaperAI-Setup.exe.

.PARAMETER IncludeInstaller
    Also sign/verify dist\WallpaperAI-Setup.exe when it exists (together with
    -Dist or default targets).

.PARAMETER Thumbprint
    SHA-1 thumbprint of a code-signing certificate in Cert:\CurrentUser\My.
    Overrides environment variables and the local auto-detected certificate.

.PARAMETER PfxPath
    Path to a .pfx/.p12 file. Takes precedence over -Thumbprint/store lookup.
    Use -PfxPassword or env WALLPAPERAI_SIGN_PFX_PASSWORD for the password.

.PARAMETER PfxPassword
    PFX password as SecureString or plain string. Prefer the environment
    variable WALLPAPERAI_SIGN_PFX_PASSWORD to keep it out of shell history.
    The password is never logged or printed.

.PARAMETER Subject
    Certificate subject to auto-select from Cert:\CurrentUser\My. Default is
    env WALLPAPERAI_SIGN_SUBJECT or 'CN=Wallpaper AI'. A wanted RDN subset
    matches (CN=Wallpaper AI matches CN=Wallpaper AI, O=Wallpaper AI).

.PARAMETER TimestampUrl
    RFC 3161 timestamp server URL. Default: http://timestamp.digicert.com.

.PARAMETER NoTimestamp
    Sign without a timestamp. Cannot be combined with -RequireTimestamp.

.PARAMETER RequireTimestamp
    Fail instead of falling back to an untimestamped signature when the
    timestamp server cannot be reached. Cannot be combined with -NoTimestamp.

.PARAMETER VerifyOnly
    Do not sign; only verify existing signatures on the target files. If
    -Thumbprint is given, the signer must match that certificate.

.PARAMETER SkipMissing
    Explicitly accept skipping nonexistent target files (this is already the
    default for optional targets). Cannot be combined with -StrictPaths.

.PARAMETER StrictPaths
    Fail if any requested target file does not exist (instead of skipping it).

.PARAMETER Check
    Quiet availability check for build automation: exit 0 when both a signing
    certificate and signtool.exe can be resolved, exit 1 otherwise. Prints a
    single line starting with 'Signing available:' or 'Signing unavailable:'.
    No files are signed and no password is printed.

.PARAMETER TimeoutSeconds
    Per-process timeout for signtool.exe calls in seconds (default 60).

.EXAMPLE
    .\scripts\sign.ps1 -Dist
    Sign the staged dist executables (without the installer) using the local certificate.

.EXAMPLE
    .\scripts\sign.ps1 -Installer
    Sign only dist\WallpaperAI-Setup.exe.

.EXAMPLE
    .\scripts\sign.ps1
    Sign dist targets and the installer (if present).

.EXAMPLE
    .\scripts\sign.ps1 -Paths C:\temp\a.exe,C:\temp\b.exe -TimestampUrl http://timestamp.sectigo.com

.EXAMPLE
    $env:WALLPAPERAI_SIGN_PFX = 'D:\certs\wallpaperai.pfx'
    $env:WALLPAPERAI_SIGN_PFX_PASSWORD = '...'
    .\scripts\sign.ps1 -Dist -RequireTimestamp

.EXAMPLE
    .\scripts\sign.ps1 -VerifyOnly -Dist
#>
[CmdletBinding()]
param(
    [string[]]$Paths,
    [switch]$Dist,
    [switch]$Installer,
    [switch]$IncludeInstaller,
    [string]$Thumbprint,
    [string]$PfxPath,
    [object]$PfxPassword,
    [string]$Subject = $(if ($env:WALLPAPERAI_SIGN_SUBJECT) { $env:WALLPAPERAI_SIGN_SUBJECT } else { 'CN=Wallpaper AI' }),
    [string]$TimestampUrl = 'http://timestamp.digicert.com',
    [switch]$NoTimestamp,
    [switch]$RequireTimestamp,
    [switch]$VerifyOnly,
    [switch]$SkipMissing,
    [switch]$StrictPaths,
    [switch]$Check,
    [ValidateRange(5, 900)]
    [int]$TimeoutSeconds = 60
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = Split-Path -Parent $PSScriptRoot
$CodeSigningEkuOid = '1.3.6.1.5.5.7.3.3'
$script:SignToolPath = $null

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

function ConvertTo-DnParts {
    param([string]$Dn)
    $parts = New-Object System.Collections.Generic.List[string]
    if ([string]::IsNullOrWhiteSpace($Dn)) { return @() }
    $sb = New-Object System.Text.StringBuilder
    $inQuotes = $false
    $escaped = $false
    foreach ($ch in $Dn.ToCharArray()) {
        if ($escaped) { [void]$sb.Append($ch); $escaped = $false; continue }
        if ($ch -eq '\') { $escaped = $true; [void]$sb.Append($ch); continue }
        if ($ch -eq '"') { $inQuotes = -not $inQuotes; continue }
        if ($ch -eq ',' -and -not $inQuotes) {
            $p = $sb.ToString().Trim()
            if ($p -match '^([^=]+?)\s*=\s*(.*)$') { $p = ($Matches[1].Trim() + '=' + $Matches[2].Trim()) }
            if ($p.Length -gt 0) { $parts.Add($p) }
            [void]$sb.Clear()
            continue
        }
        [void]$sb.Append($ch)
    }
    $p = $sb.ToString().Trim()
    if ($p -match '^([^=]+?)\s*=\s*(.*)$') { $p = ($Matches[1].Trim() + '=' + $Matches[2].Trim()) }
    if ($p.Length -gt 0) { $parts.Add($p) }
    return @($parts.ToArray())
}

function Test-SubjectMatch {
    param([string]$CertSubject, [string]$WantedSubject)
    $wanted = @(ConvertTo-DnParts $WantedSubject)
    if ($wanted.Count -eq 0) { return $false }
    $have = @(ConvertTo-DnParts $CertSubject)
    foreach ($w in $wanted) {
        $found = $false
        foreach ($h in $have) { if ($h -ieq $w) { $found = $true; break } }
        if (-not $found) { return $false }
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
    try {
        $asn = New-Object System.Security.Cryptography.AsnEncodedData -ArgumentList @($ekuExt.Oid, $ekuExt.RawData)
        $eku = New-Object System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension -ArgumentList @($asn, [bool]$ekuExt.Critical)
        foreach ($oid in $eku.EnhancedKeyUsages) {
            if ($oid.Value -eq $CodeSigningEkuOid) { return 'Present' }
        }
        return 'Other'
    } catch {
        return 'Other'
    }
}

function Test-CertIsCa {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    $bcExt = $null
    foreach ($ext in $Cert.Extensions) {
        if ($ext.Oid.Value -eq '2.5.29.19') { $bcExt = $ext; break }
    }
    if ($null -eq $bcExt) { return $false }
    try {
        $asn = New-Object System.Security.Cryptography.AsnEncodedData -ArgumentList @($bcExt.Oid, $bcExt.RawData)
        $bc = New-Object System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension -ArgumentList @($asn, [bool]$bcExt.Critical)
        return [bool]$bc.CertificateAuthority
    } catch {
        return $false
    }
}

function ConvertFrom-SecureValue {
    param([object]$Value)
    if ($null -eq $Value) { return $null }
    if ($Value -is [System.Security.SecureString]) {
        $bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($Value)
        try {
            return [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
        } finally {
            [System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
        }
    }
    return [string]$Value
}

# Quote one argument using the Windows command-line rules (CommandLineToArgvW).
function ConvertTo-WinArg {
    param([AllowEmptyString()][string]$Arg)
    if ($null -eq $Arg) { return '""' }
    if ($Arg.Length -gt 0 -and $Arg -notmatch '[\s"]') { return $Arg }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append('"')
    $backslashes = 0
    foreach ($ch in $Arg.ToCharArray()) {
        if ($ch -eq '\') { $backslashes++; continue }
        if ($ch -eq '"') {
            if ($backslashes -gt 0) { [void]$sb.Append(('\' * ($backslashes * 2))) }
            [void]$sb.Append('\"')
            $backslashes = 0
            continue
        }
        if ($backslashes -gt 0) { [void]$sb.Append(('\' * $backslashes)); $backslashes = 0 }
        [void]$sb.Append($ch)
    }
    if ($backslashes -gt 0) { [void]$sb.Append(('\' * ($backslashes * 2))) }
    [void]$sb.Append('"')
    return $sb.ToString()
}

# Runs a process without a shell, with stdin closed (so nothing can prompt),
# captured stdout/stderr and a timeout. The secret (PFX password), if any, is
# masked in the returned output and never logged.
function Invoke-Process {
    param(
        [Parameter(Mandatory)][string]$Exe,
        [string[]]$Arguments = @(),
        [int]$TimeoutSeconds = 60,
        [string]$Secret = $null
    )
    $maskedArgs = @()
    $maskNext = $false
    foreach ($a in $Arguments) {
        if ($maskNext) { $maskedArgs += '***'; $maskNext = $false; continue }
        if ($a -eq '/p') { $maskedArgs += $a; $maskNext = $true; continue }
        $maskedArgs += $a
    }
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe
    $psi.Arguments = (($Arguments | ForEach-Object { ConvertTo-WinArg $_ }) -join ' ')
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    try {
        [void]$proc.Start()
        try { $proc.StandardInput.Close() } catch { }
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()
        $exited = $proc.WaitForExit($TimeoutSeconds * 1000)
        if (-not $exited) {
            try { $proc.Kill() } catch { }
            try { [void]$proc.WaitForExit(5000) } catch { }
            return [pscustomobject]@{
                ExitCode = -1
                TimedOut = $true
                Output   = ("Timed out after {0} s: {1} {2}" -f $TimeoutSeconds, (Split-Path -Leaf $Exe), ($maskedArgs -join ' '))
            }
        }
        $proc.WaitForExit()
        $out = ''
        $err = ''
        try { $out = $outTask.Result } catch { }
        try { $err = $errTask.Result } catch { }
        $text = (($out, $err) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }) -join "`n"
        if (-not [string]::IsNullOrEmpty($Secret)) { $text = $text.Replace($Secret, '***') }
        return [pscustomobject]@{
            ExitCode = [int]$proc.ExitCode
            TimedOut = $false
            Output   = $text.Trim()
        }
    } catch {
        return [pscustomobject]@{
            ExitCode = -1
            TimedOut = $false
            Output   = ("Failed to start {0}: {1}" -f $Exe, $_.Exception.Message)
        }
    } finally {
        if ($null -ne $proc) { $proc.Dispose() }
    }
}

function Find-SignTool {
    if (-not [string]::IsNullOrWhiteSpace($env:SIGNTOOL_EXE)) {
        $candidate = $env:SIGNTOOL_EXE
        if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            throw "SIGNTOOL_EXE is set to '$candidate', but that file does not exist."
        }
        return $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($candidate)
    }
    $kitRoots = @()
    foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
        if (-not [string]::IsNullOrWhiteSpace($base)) {
            $root = Join-Path $base 'Windows Kits\10\bin'
            if (($kitRoots -notcontains $root) -and (Test-Path -LiteralPath $root -PathType Container)) { $kitRoots += $root }
        }
    }
    $candidates = @()
    foreach ($root in $kitRoots) {
        foreach ($dir in @(Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue)) {
            $ver = $null
            if ([version]::TryParse($dir.Name, [ref]$ver)) {
                $exe = Join-Path $dir.FullName 'x64\signtool.exe'
                if (Test-Path -LiteralPath $exe -PathType Leaf) {
                    $candidates += [pscustomobject]@{ Version = $ver; Path = $exe }
                }
            }
        }
    }
    if ($candidates.Count -gt 0) {
        $best = @($candidates | Sort-Object -Property Version -Descending)[0]
        return $best.Path
    }
    $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($null -ne $cmd) { return $cmd.Source }
    return $null
}

# ---------------------------------------------------------------------------
# Certificate resolution
# ---------------------------------------------------------------------------

function Assert-UsableSigningCert {
    param(
        [System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert,
        [string]$Label
    )
    if (-not $Cert.HasPrivateKey) { throw "$Label has no private key and cannot sign." }
    if ($Cert.NotAfter -le (Get-Date)) { throw ("{0} expired on {1}." -f $Label, $Cert.NotAfter.ToString('yyyy-MM-dd HH:mm:ss')) }
    $ekuState = Get-CodeSigningEkuState -Cert $Cert
    if ($ekuState -eq 'Other') { throw "$Label has an EKU extension that does not include Code Signing ($CodeSigningEkuOid)." }
    if ($ekuState -eq 'Absent') { Write-Warning "$Label has no EKU extension; proceeding because it was selected explicitly, but the Code Signing EKU is recommended." }
    if (Test-CertIsCa -Cert $Cert) {
        throw ("{0} has BasicConstraints CA=true. Authenticode rejects CA certificates used directly as signing certificates (TRUST_E_BASIC_CONSTRAINTS 0x80096019); use an end-entity code-signing certificate." -f $Label)
    }
}

function Resolve-StoreCertByThumbprint {
    param([string]$ThumbprintValue, [string]$SourceLabel)
    $normalized = ($ThumbprintValue -replace '[^0-9A-Fa-f]', '').ToUpperInvariant()
    if ($normalized.Length -ne 40) {
        throw "Invalid certificate thumbprint '$ThumbprintValue' ($SourceLabel): expected 40 hexadecimal characters."
    }
    $cert = Get-ChildItem -Path Cert:\CurrentUser\My | Where-Object { $_.Thumbprint -eq $normalized } | Select-Object -First 1
    if ($null -eq $cert) {
        throw ("No certificate with thumbprint $normalized was found in Cert:\CurrentUser\My ($SourceLabel).`n" +
               "Import the certificate with its private key into Cert:\CurrentUser\My, or use -PfxPath / WALLPAPERAI_SIGN_PFX instead. See docs\SIGNING.md.")
    }
    Assert-UsableSigningCert -Cert $cert -Label "Certificate $normalized ($SourceLabel)"
    return $cert
}

function New-PfxSigningContext {
    param(
        [string]$PfxFullPath,
        [string]$SourceLabel,
        [object]$PasswordValue,
        [string]$PasswordSourceLabel
    )
    if (-not (Test-Path -LiteralPath $PfxFullPath -PathType Leaf)) {
        throw "PFX file not found: $PfxFullPath ($SourceLabel). Set -PfxPath or WALLPAPERAI_SIGN_PFX to an existing .pfx file."
    }
    $secret = $null
    if ($null -ne $PasswordValue) { $secret = ConvertFrom-SecureValue -Value $PasswordValue }
    $loadPassword = ''
    if ($null -ne $secret) { $loadPassword = [string]$secret }
    $pfxCert = $null
    try {
        try {
            $pfxCert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 -ArgumentList @(
                $PfxFullPath,
                $loadPassword,
                [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet
            )
        } catch {
            if ($null -eq $secret) {
                $hint = 'The PFX could not be opened with an empty password. Supply -PfxPassword or set WALLPAPERAI_SIGN_PFX_PASSWORD.'
            } else {
                $hint = 'The PFX could not be opened with the supplied password (wrong password or corrupt file).'
            }
            throw ("Failed to open PFX '$PfxFullPath': $($_.Exception.Message)`n$hint")
        }
        Assert-UsableSigningCert -Cert $pfxCert -Label "Certificate in PFX '$PfxFullPath'"
        $thumb = $pfxCert.Thumbprint
        $subj = $pfxCert.Subject
        $notBefore = $pfxCert.NotBefore
        $notAfter = $pfxCert.NotAfter
    } finally {
        if ($null -ne $pfxCert) { $pfxCert.Dispose() }
    }
    return [pscustomobject]@{
        Mode         = 'Pfx'
        Source       = $SourceLabel
        Subject      = $subj
        Thumbprint   = $thumb
        NotBefore    = $notBefore
        NotAfter     = $notAfter
        Cert         = $null
        PfxPath      = $PfxFullPath
        PfxSecret    = $secret
        PasswordFrom = $PasswordSourceLabel
    }
}

function Resolve-AutoStoreCert {
    param([string]$SubjectDn)
    $now = Get-Date
    $certs = @(Get-ChildItem -Path Cert:\CurrentUser\My | Where-Object {
        $_.HasPrivateKey -and
        (Test-SubjectMatch -CertSubject $_.Subject -WantedSubject $SubjectDn) -and
        ((Get-CodeSigningEkuState -Cert $_) -eq 'Present') -and
        (-not (Test-CertIsCa -Cert $_)) -and
        ($_.NotBefore -le $now.AddMinutes(5)) -and
        ($_.NotAfter -gt $now)
    } | Sort-Object NotAfter -Descending)
    if ($certs.Count -eq 0) { return $null }
    return $certs[0]
}

function Resolve-SigningContext {
    # 1. Explicit -PfxPath
    if (-not [string]::IsNullOrWhiteSpace($PfxPath)) {
        $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PfxPath)
        $pwValue = $null
        $pwSource = 'none'
        if ($null -ne $PfxPassword) {
            $pwValue = $PfxPassword
            $pwSource = '-PfxPassword'
        } elseif (-not [string]::IsNullOrEmpty($env:WALLPAPERAI_SIGN_PFX_PASSWORD)) {
            $pwValue = $env:WALLPAPERAI_SIGN_PFX_PASSWORD
            $pwSource = 'env WALLPAPERAI_SIGN_PFX_PASSWORD'
        }
        return (New-PfxSigningContext -PfxFullPath $full -SourceLabel 'PFX (-PfxPath)' -PasswordValue $pwValue -PasswordSourceLabel $pwSource)
    }

    # 2. Explicit -Thumbprint or env WALLPAPERAI_SIGN_THUMBPRINT
    $tp = $Thumbprint
    $tpSource = '-Thumbprint'
    if ([string]::IsNullOrWhiteSpace($tp) -and -not [string]::IsNullOrWhiteSpace($env:WALLPAPERAI_SIGN_THUMBPRINT)) {
        $tp = $env:WALLPAPERAI_SIGN_THUMBPRINT
        $tpSource = 'env WALLPAPERAI_SIGN_THUMBPRINT'
    }
    if (-not [string]::IsNullOrWhiteSpace($tp)) {
        $cert = Resolve-StoreCertByThumbprint -ThumbprintValue $tp -SourceLabel $tpSource
        return [pscustomobject]@{
            Mode         = 'Store'
            Source       = $tpSource
            Subject      = $cert.Subject
            Thumbprint   = $cert.Thumbprint
            NotBefore    = $cert.NotBefore
            NotAfter     = $cert.NotAfter
            Cert         = $cert
            PfxPath      = $null
            PfxSecret    = $null
            PasswordFrom = 'none'
        }
    }

    # 3. env WALLPAPERAI_SIGN_PFX
    if (-not [string]::IsNullOrWhiteSpace($env:WALLPAPERAI_SIGN_PFX)) {
        $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($env:WALLPAPERAI_SIGN_PFX)
        $pwValue = $null
        $pwSource = 'none'
        if (-not [string]::IsNullOrEmpty($env:WALLPAPERAI_SIGN_PFX_PASSWORD)) {
            $pwValue = $env:WALLPAPERAI_SIGN_PFX_PASSWORD
            $pwSource = 'env WALLPAPERAI_SIGN_PFX_PASSWORD'
        }
        return (New-PfxSigningContext -PfxFullPath $full -SourceLabel 'env WALLPAPERAI_SIGN_PFX' -PasswordValue $pwValue -PasswordSourceLabel $pwSource)
    }

    # 4. Auto-detected local certificate in Cert:\CurrentUser\My
    $cert = Resolve-AutoStoreCert -SubjectDn $Subject
    if ($null -ne $cert) {
        return [pscustomobject]@{
            Mode         = 'Store'
            Source       = "Cert:\CurrentUser\My (auto-detected subject '$Subject')"
            Subject      = $cert.Subject
            Thumbprint   = $cert.Thumbprint
            NotBefore    = $cert.NotBefore
            NotAfter     = $cert.NotAfter
            Cert         = $cert
            PfxPath      = $null
            PfxSecret    = $null
            PasswordFrom = 'none'
        }
    }

    throw ("No usable code-signing certificate found.`n" +
           "Looked for a certificate in Cert:\CurrentUser\My with subject matching '$Subject', private key, Code Signing EKU ($CodeSigningEkuOid), current validity and no CA=true constraint.`n" +
           "Create and trust a local code-signing certificate for the current user:`n" +
           "  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\create-signing-cert.ps1`n" +
           "Or provide a certificate explicitly: -Thumbprint <sha1>, -PfxPath <file> [-PfxPassword <secret>], or env WALLPAPERAI_SIGN_THUMBPRINT / WALLPAPERAI_SIGN_PFX (+ WALLPAPERAI_SIGN_PFX_PASSWORD). See docs\SIGNING.md.")
}

# ---------------------------------------------------------------------------
# Target resolution
# ---------------------------------------------------------------------------

function Get-TargetEntries {
    param(
        [string[]]$ExplicitPaths,
        [bool]$InstallerOnly,
        [bool]$IncludeDistTargets,
        [bool]$IncludeInstaller,
        [bool]$Strict
    )
    $distRoot = Join-Path $RepoRoot 'dist\WallpaperAI'
    $setupExe = Join-Path $RepoRoot 'dist\WallpaperAI-Setup.exe'
    $raw = New-Object System.Collections.Generic.List[object]

    if ($InstallerOnly) {
        $raw.Add([pscustomobject]@{ Path = $setupExe; Required = $true; Silent = $false; Label = 'installer' })
    } else {
        if ($IncludeDistTargets) {
            foreach ($name in @('WallpaperAI.exe', 'WallpaperAIService.exe', 'WallpaperAIUserAgent.exe', 'WallpaperAIInferenceWorker.exe', 'tools\wai-cli.exe')) {
                $raw.Add([pscustomobject]@{
                    Path     = (Join-Path $distRoot $name)
                    Required = ($name -ne 'tools\wai-cli.exe')
                    Silent   = ($name -eq 'tools\wai-cli.exe')
                    Label    = 'dist target'
                })
            }
        }
        foreach ($p in $ExplicitPaths) {
            $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($p)
            $raw.Add([pscustomobject]@{ Path = $full; Required = $true; Silent = $false; Label = 'explicit path' })
        }
        if ($IncludeInstaller) {
            $raw.Add([pscustomobject]@{ Path = $setupExe; Required = $false; Silent = $false; Label = 'installer' })
        }
    }

    $files = New-Object System.Collections.Generic.List[string]
    $missingStrict = New-Object System.Collections.Generic.List[string]
    $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($r in $raw) {
        if ($seen.Contains($r.Path)) { continue }
        [void]$seen.Add($r.Path)
        if (Test-Path -LiteralPath $r.Path -PathType Leaf) {
            $files.Add($r.Path)
        } else {
            if ($Strict -and $r.Required) {
                $missingStrict.Add($r.Path)
            } elseif (-not $r.Silent) {
                Write-Warning ("Skipping missing {0}: {1}" -f $r.Label, $r.Path)
            }
        }
    }
    if ($Strict -and $missingStrict.Count -gt 0) {
        throw ("Missing target file(s) with -StrictPaths:`n  " + ($missingStrict -join "`n  "))
    }
    if ($files.Count -eq 0) {
        $checked = @($raw | ForEach-Object { $_.Path }) -join "`n  "
        throw ("No existing target files found to sign/verify. Checked:`n  " + $checked)
    }
    return @($files.ToArray())
}

# ---------------------------------------------------------------------------
# Signing + verification
# ---------------------------------------------------------------------------

function Get-SignArguments {
    param($Context, [string]$FilePath, [bool]$Timestamp, [string]$TimestampUrlValue)
    $a = New-Object System.Collections.Generic.List[string]
    $a.Add('sign')
    $a.Add('/fd'); $a.Add('sha256')
    if ($Context.Mode -eq 'Pfx') {
        $a.Add('/f'); $a.Add($Context.PfxPath)
        if (-not [string]::IsNullOrEmpty($Context.PfxSecret)) {
            $a.Add('/p'); $a.Add($Context.PfxSecret)
        }
    } else {
        $a.Add('/sha1'); $a.Add($Context.Thumbprint)
    }
    if ($Timestamp) {
        $a.Add('/tr'); $a.Add($TimestampUrlValue)
        $a.Add('/td'); $a.Add('sha256')
    }
    $a.Add($FilePath)
    return @($a.ToArray())
}

function Invoke-SignFile {
    param($Context, [string]$FilePath, [string]$SignTool)
    $secret = $null
    if ($Context.Mode -eq 'Pfx') { $secret = $Context.PfxSecret }

    if ($NoTimestamp) {
        $args = @(Get-SignArguments -Context $Context -FilePath $FilePath -Timestamp $false -TimestampUrlValue $TimestampUrl)
        $res = Invoke-Process -Exe $SignTool -Arguments $args -TimeoutSeconds $TimeoutSeconds -Secret $secret
        if ($res.ExitCode -ne 0) {
            $why = if ($res.TimedOut) { 'timed out' } else { "exit code $($res.ExitCode)" }
            throw ("signtool sign failed for '$FilePath' ($why).`n$($res.Output)")
        }
        return 'none'
    }

    $args = @(Get-SignArguments -Context $Context -FilePath $FilePath -Timestamp $true -TimestampUrlValue $TimestampUrl)
    $res = Invoke-Process -Exe $SignTool -Arguments $args -TimeoutSeconds $TimeoutSeconds -Secret $secret
    if ($res.ExitCode -eq 0) { return 'RFC3161' }

    $why = if ($res.TimedOut) { "timed out after $TimeoutSeconds s" } else { "exit code $($res.ExitCode)" }
    if ($RequireTimestamp) {
        throw ("signtool sign with timestamp failed for '$FilePath' ($why) and -RequireTimestamp is set.`n$($res.Output)")
    }
    $flatOut = (($res.Output -replace "`r?`n", ' | ') -replace '\s+', ' ').Trim()
    Write-Warning ("Timestamping via $TimestampUrl failed for '$FilePath' ($why); retrying without timestamp. Output: $flatOut")

    $args2 = @(Get-SignArguments -Context $Context -FilePath $FilePath -Timestamp $false -TimestampUrlValue $TimestampUrl)
    $res2 = Invoke-Process -Exe $SignTool -Arguments $args2 -TimeoutSeconds $TimeoutSeconds -Secret $secret
    if ($res2.ExitCode -ne 0) {
        $why2 = if ($res2.TimedOut) { 'timed out' } else { "exit code $($res2.ExitCode)" }
        throw ("signtool sign (without timestamp) failed for '$FilePath' ($why2).`n$($res2.Output)")
    }
    return 'none (timestamp failed, signed without timestamp)'
}

function Test-FileSignature {
    param(
        [string]$FilePath,
        [string]$SignTool,
        [string]$ExpectedThumbprint = $null,
        [bool]$EnforceExpected = $false
    )
    $errors = New-Object System.Collections.Generic.List[string]
    $result = [pscustomobject]@{
        FilePath        = $FilePath
        Ok              = $false
        Status          = 'Unknown'
        StatusMessage   = ''
        SignerSubject   = ''
        Thumbprint      = ''
        Timestamped     = $false
        TimestampSubject = ''
        SigntoolOk      = $false
        ChainOk         = $false
        Errors          = @()
        Size            = 0
        LastWriteTime   = $null
    }
    $fi = Get-Item -LiteralPath $FilePath -ErrorAction SilentlyContinue
    if ($null -ne $fi) { $result.Size = $fi.Length; $result.LastWriteTime = $fi.LastWriteTime }

    $auth = $null
    try {
        $auth = Get-AuthenticodeSignature -LiteralPath $FilePath -ErrorAction Stop
    } catch {
        $errors.Add("Get-AuthenticodeSignature failed: $($_.Exception.Message)")
    }
    if ($null -ne $auth) {
        $result.Status = [string]$auth.Status
        $result.StatusMessage = [string]$auth.StatusMessage
        if ($auth.Status -ne 'Valid') {
            $errors.Add("Get-AuthenticodeSignature status is '$($auth.Status)' ($($auth.StatusMessage)).")
        }
        if ($null -ne $auth.SignerCertificate) {
            $result.SignerSubject = $auth.SignerCertificate.Subject
            $result.Thumbprint = $auth.SignerCertificate.Thumbprint
            if ($EnforceExpected -and -not [string]::IsNullOrEmpty($ExpectedThumbprint) -and $result.Thumbprint -ne $ExpectedThumbprint) {
                $errors.Add("Signer certificate thumbprint $($result.Thumbprint) does not match expected $ExpectedThumbprint.")
            }
            $chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
            try {
                # Self-signed local certificates have no CRL/OCSP; skip revocation
                # here (Get-AuthenticodeSignature/WinVerifyTrust remains authoritative
                # for full signature + timestamp validity). Only trust + validity is checked.
                $chain.ChainPolicy.RevocationMode = [System.Security.Cryptography.X509Certificates.X509RevocationMode]::NoCheck
                $chain.ChainPolicy.VerificationFlags = [System.Security.Cryptography.X509Certificates.X509VerificationFlags]::NoFlag
                $built = $chain.Build($auth.SignerCertificate)
                $statuses = @()
                foreach ($s in $chain.ChainStatus) {
                    $statuses += ("{0}: {1}" -f $s.Status, ([string]$s.StatusInformation).Trim())
                }
                if ($built -and $statuses.Count -eq 0) {
                    $result.ChainOk = $true
                } else {
                    $errors.Add("Signer certificate chain is not trusted: $($statuses -join '; ')")
                }
            } catch {
                $errors.Add("Signer certificate chain check failed: $($_.Exception.Message)")
            } finally {
                $chain.Reset()
            }
        } else {
            $errors.Add('Signature has no signer certificate.')
        }
        if ($null -ne $auth.TimeStamperCertificate) {
            $result.Timestamped = $true
            $result.TimestampSubject = $auth.TimeStamperCertificate.Subject
        }
    }

    if (-not [string]::IsNullOrEmpty($SignTool)) {
        $verify = Invoke-Process -Exe $SignTool -Arguments @('verify', '/pa', $FilePath) -TimeoutSeconds $TimeoutSeconds
        if ($verify.ExitCode -eq 0) {
            $result.SigntoolOk = $true
        } else {
            $why = if ($verify.TimedOut) { 'timed out' } else { "exit code $($verify.ExitCode)" }
            $errors.Add("signtool verify /pa failed ($why): $($verify.Output)")
        }
    } else {
        $errors.Add('signtool.exe is required for verification but was not found.')
    }

    $result.Errors = @($errors.ToArray())
    $result.Ok = ($errors.Count -eq 0)
    return $result
}

function New-FailedResult {
    param([string]$FilePath, [string]$Message)
    $fi = Get-Item -LiteralPath $FilePath -ErrorAction SilentlyContinue
    $size = 0
    $mtime = $null
    if ($null -ne $fi) { $size = $fi.Length; $mtime = $fi.LastWriteTime }
    return [pscustomobject]@{
        FilePath         = $FilePath
        Ok               = $false
        Status           = 'Failed'
        StatusMessage    = $Message
        SignerSubject    = ''
        Thumbprint       = ''
        Timestamped      = $false
        TimestampSubject = ''
        SigntoolOk       = $false
        ChainOk          = $false
        Errors           = @($Message)
        Size             = $size
        LastWriteTime    = $mtime
    }
}

function Write-ResultSummary {
    param([string]$Title, [object[]]$Items)
    Write-Host ''
    Write-Host $Title -ForegroundColor Cyan
    foreach ($it in $Items) {
        $color = if ($it.Ok) { 'Green' } else { 'Red' }
        $tag = if ($it.Ok) { '[ok]' } else { '[FAIL]' }
        $ts = if ($it.Timestamped) { 'RFC3161 timestamp present' } else { 'not timestamped' }
        $st = if ($it.SigntoolOk) { 'OK' } else { 'failed' }
        $ch = if ($it.ChainOk) { 'trusted' } else { 'not trusted' }
        $signer = if ([string]::IsNullOrEmpty($it.SignerSubject)) { '(none)' } else { $it.SignerSubject }
        $thumb = if ([string]::IsNullOrEmpty($it.Thumbprint)) { '(none)' } else { $it.Thumbprint }
        $mtimeText = '?'
        if ($null -ne $it.LastWriteTime) { $mtimeText = $it.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss') }
        Write-Host ("{0} {1}" -f $tag, $it.FilePath) -ForegroundColor $color
        Write-Host ("     signer: {0} | thumbprint: {1} | status: {2} | timestamp: {3} | signtool /pa: {4} | chain: {5}" -f $signer, $thumb, $it.Status, $ts, $st, $ch)
        Write-Host ("     size: {0} bytes | modified: {1}" -f $it.Size, $mtimeText)
        foreach ($e in $it.Errors) {
            $flat = (([string]$e -replace "`r?`n", ' | ') -replace '\s+', ' ').Trim()
            Write-Host ("     ! {0}" -f $flat) -ForegroundColor Red
        }
    }
}

# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

try {
    if ($NoTimestamp -and $RequireTimestamp) { throw 'Cannot combine -NoTimestamp with -RequireTimestamp.' }
    if ($StrictPaths -and $SkipMissing) { throw 'Cannot combine -StrictPaths with -SkipMissing.' }
    $explicitPaths = @()
    if ($null -ne $Paths) {
        foreach ($p in $Paths) {
            if ([string]::IsNullOrWhiteSpace($p)) { continue }
            $candidate = $p.Trim()
            # "powershell -File sign.ps1 -Paths a.exe,b.exe" binds the comma list
            # as one string; split it unless a file with that literal name exists.
            if ($candidate -match ',' -and -not (Test-Path -LiteralPath $candidate)) {
                foreach ($part in ($candidate -split ',')) {
                    $t = $part.Trim().Trim('"')
                    if ($t.Length -gt 0) { $explicitPaths += $t }
                }
            } else {
                $explicitPaths += $candidate
            }
        }
    }
    if ($Installer -and ($explicitPaths.Count -gt 0 -or $Dist -or $IncludeInstaller)) {
        throw 'Cannot combine -Installer with -Paths, -Dist or -IncludeInstaller: -Installer signs only dist\WallpaperAI-Setup.exe.'
    }
    if (-not $NoTimestamp -and $TimestampUrl -notmatch '^https?://') {
        throw "TimestampUrl must be an http:// or https:// URL (got '$TimestampUrl'). Use -NoTimestamp to sign without a timestamp."
    }

    $signtool = Find-SignTool
    if ($null -eq $signtool) {
        $msg = "signtool.exe was not found. Install the Windows SDK Signing Tools or set SIGNTOOL_EXE. Searched Windows Kits 10 bin\x64, PATH and SIGNTOOL_EXE."
        if ($Check) { Write-Host ("Signing unavailable: " + $msg); exit 1 }
        throw $msg
    }

    if ($Check) {
        try {
            $ctx = Resolve-SigningContext
            $desc = "certificate '{0}' [{1}] via {2}; signtool: {3}" -f $ctx.Subject, $ctx.Thumbprint, $ctx.Source, $signtool
            Write-Host ("Signing available: " + $desc)
            exit 0
        } catch {
            $one = (($_.Exception.Message -replace "`r?`n", ' | ') -replace '\s+', ' ').Trim()
            Write-Host ("Signing unavailable: " + $one)
            exit 1
        }
    }

    $installerOnly = [bool]$Installer
    $includeDist = (-not $installerOnly) -and ($Dist -or ($explicitPaths.Count -eq 0))
    $includeInstaller = (-not $installerOnly) -and ($IncludeInstaller -or ($explicitPaths.Count -eq 0 -and -not $Dist))
    $targets = @(Get-TargetEntries -ExplicitPaths $explicitPaths -InstallerOnly $installerOnly -IncludeDistTargets $includeDist -IncludeInstaller $includeInstaller -Strict ([bool]$StrictPaths))
    $results = New-Object System.Collections.Generic.List[object]
    $failed = 0

    if ($VerifyOnly) {
        $expectedTp = $null
        if (-not [string]::IsNullOrWhiteSpace($Thumbprint)) {
            $expectedTp = ($Thumbprint -replace '[^0-9A-Fa-f]', '').ToUpperInvariant()
            if ($expectedTp.Length -ne 40) { throw "Invalid -Thumbprint '$Thumbprint': expected 40 hexadecimal characters." }
        }
        Write-Host ("Verifying {0} file(s) with {1}" -f $targets.Count, $signtool) -ForegroundColor Cyan
        foreach ($f in $targets) {
            Write-Host ("Verifying {0} ..." -f $f)
            $r = $null
            try {
                $r = Test-FileSignature -FilePath $f -SignTool $signtool -ExpectedThumbprint $expectedTp -EnforceExpected ($null -ne $expectedTp)
            } catch {
                $r = New-FailedResult -FilePath $f -Message $_.Exception.Message
            }
            $results.Add($r)
            if (-not $r.Ok) { $failed++ }
        }
        Write-ResultSummary -Title 'Signature verification summary' -Items @($results.ToArray())
        Write-Host ''
        if ($failed -eq 0) {
            Write-Host ("Verified {0} of {0} file(s) successfully." -f $targets.Count) -ForegroundColor Green
            exit 0
        }
        Write-Host ("Verification failed for {0} of {1} file(s)." -f $failed, $targets.Count) -ForegroundColor Red
        exit 1
    }

    $ctx = Resolve-SigningContext
    Write-Host ("Signing {0} file(s) with certificate '{1}' [{2}] via {3}" -f $targets.Count, $ctx.Subject, $ctx.Thumbprint, $ctx.Source) -ForegroundColor Cyan
    Write-Host ("signtool: {0}" -f $signtool)
    if ($NoTimestamp) {
        Write-Host 'Timestamp: disabled (-NoTimestamp)'
    } elseif ($RequireTimestamp) {
        Write-Host ("Timestamp: required ({0})" -f $TimestampUrl)
    } else {
        Write-Host ("Timestamp: {0} (falls back to no timestamp on failure)" -f $TimestampUrl)
    }

    foreach ($f in $targets) {
        Write-Host ("Signing {0} ..." -f $f)
        $r = $null
        try {
            $mode = Invoke-SignFile -Context $ctx -FilePath $f -SignTool $signtool
            if ($mode -eq 'RFC3161') { Write-Host '     signtool sign: OK (RFC3161 timestamped)' }
            else { Write-Host ("     signtool sign: OK ({0})" -f $mode) }
            $r = Test-FileSignature -FilePath $f -SignTool $signtool -ExpectedThumbprint $ctx.Thumbprint -EnforceExpected $true
        } catch {
            $r = New-FailedResult -FilePath $f -Message $_.Exception.Message
        }
        $results.Add($r)
        if (-not $r.Ok) { $failed++ }
    }

    Write-ResultSummary -Title 'Signing summary' -Items @($results.ToArray())
    Write-Host ''
    if ($failed -eq 0) {
        Write-Host ("Signed and verified {0} file(s) successfully." -f $targets.Count) -ForegroundColor Green
        exit 0
    }
    Write-Host ("Signing or verification failed for {0} of {1} file(s)." -f $failed, $targets.Count) -ForegroundColor Red
    exit 1
} catch {
    Write-Host ''
    Write-Host ("[error] {0}" -f $_.Exception.Message) -ForegroundColor Red
    exit 1
}
