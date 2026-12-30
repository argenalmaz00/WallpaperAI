# Code signing (Authenticode)

Wallpaper AI ships Authenticode-signed Windows executables and installer:

- `dist\WallpaperAI\WallpaperAI.exe` (GUI)
- `dist\WallpaperAI\WallpaperAIService.exe`
- `dist\WallpaperAI\WallpaperAIUserAgent.exe`
- `dist\WallpaperAI\WallpaperAIInferenceWorker.exe`
- `dist\WallpaperAI\tools\wai-cli.exe` (when built)
- `dist\WallpaperAI-Setup.exe` (when built)

Signing is implemented in `scripts\sign.ps1` (sign + verify one or more files)
and `scripts\create-signing-cert.ps1` (create/trust the dedicated local
code-signing certificate). `scripts\build.ps1` calls both automatically when a
certificate and `signtool.exe` are available.

> **Private keys never belong in this repository.** Do not commit `.pfx`,
> `.p12`, `.pvk`, passwords or exported private keys. The local certificate's
> private key stays non-exportable in the current user's Windows certificate
> store; only its public `.cer` is written to the git-ignored `build\` folder.

---

## 1. Local self-signed certificate (what is set up on this PC)

There is no commercial Authenticode certificate on this machine, so the
project uses a dedicated self-signed code-signing certificate that is trusted
for the current Windows user (no administrator rights required):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\create-signing-cert.ps1
```

What the script creates (or reuses):

| Property | Value |
| --- | --- |
| Subject | `CN=Wallpaper AI, O=Wallpaper AI` (`-Subject` to override) |
| Friendly name | `Wallpaper AI Code Signing` (`-FriendlyName` to override) |
| Key / signature | RSA 3072-bit, SHA-256 (`-KeyLength 2048/3072/4096`) |
| Key usage | `DigitalSignature` (critical) |
| Extended key usage | Code Signing `1.3.6.1.5.5.7.3.3` |
| BasicConstraints | **absent** — end-entity leaf certificate |
| Validity | 5 years (`-Years 1..20`) |
| Private key | Non-exportable, stored in `Cert:\CurrentUser\My` |
| Public certificate | `build\signing\WallpaperAI-CodeSigning.cer` (DER, `-CerOut` to override; `build\` is git-ignored) |
| Trusted stores | `Cert:\CurrentUser\Root` and `Cert:\CurrentUser\TrustedPublisher` |

The script is idempotent: an existing valid matching certificate with a
private key is reused and re-verified. Use `-Force` to remove the old
certificate for the same subject (from `CurrentUser\My`, `Root` and
`TrustedPublisher`) and create a fresh one.

### Why the certificate has no `BasicConstraints CA=true`

A self-signed certificate placed in `Cert:\CurrentUser\Root` is already a trust
anchor for Windows; it does not need a CA flag. Adding `BasicConstraints
CA=true` to the certificate that signs the files makes Authenticode reject the
signature with `TRUST_E_BASIC_CONSTRAINTS` (`0x80096019`), and
`Get-AuthenticodeSignature` reports `UnknownError`. Windows' own `WDKTestCert`
code-signing certificate is also a leaf with only KeyUsage + Code Signing EKU.
The certificate is therefore an end-entity leaf (`-Type CodeSigningCert`).

### Trust scope and limitations

- The certificate is trusted **only on this PC for this Windows user account**
  because it lives in `Cert:\CurrentUser\Root` and
  `Cert:\CurrentUser\TrustedPublisher`. Other accounts or PCs see an untrusted
  publisher until they import `WallpaperAI-CodeSigning.cer` into their own
  `CurrentUser\Root` / `CurrentUser\TrustedPublisher` (or `LocalMachine` stores
  with admin rights).
- A local self-signed certificate is fine for local builds, testing and
  private distribution, but it is **not publicly trusted**: SmartScreen and
  other machines will not trust it by default. For public releases use a
  commercial Authenticode certificate (OV/EV) or a cloud signing service —
  see [Using a real certificate](#4-using-a-real-certificate) below.
- The private key is non-exportable in `CurrentUser\My`. Signing with it must
  happen on this machine under this user account.
- The script prints the certificate subject, thumbprint, validity, extensions,
  store trust status and chain result. To inspect it again:

```powershell
Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq 'CN=Wallpaper AI, O=Wallpaper AI' |
    Format-List Subject, Thumbprint, FriendlyName, NotBefore, NotAfter, HasPrivateKey
Get-ChildItem Cert:\CurrentUser\Root, Cert:\CurrentUser\TrustedPublisher |
    Where-Object Subject -match 'Wallpaper AI' | Format-Table Subject, Thumbprint
```

### Certificate currently installed on this workstation

Created 2026-12-30 by `scripts\create-signing-cert.ps1`:

| Field | Value |
| --- | --- |
| Subject | `CN=Wallpaper AI, O=Wallpaper AI` |
| Friendly name | `Wallpaper AI Code Signing` |
| Thumbprint (SHA-1) | `866C4D63DFD4713689D6D5BE6A327C56F1EF3CF5` |
| Serial number | `451220B2802178B84722FA9E77C245AC` |
| Valid from | 2026-12-30 20:39:47 local time |
| Valid until | 2031-12-30 20:44:47 local time |
| Key | RSA 3072, `sha256RSA` |
| Stores | `CurrentUser\My` (private key, non-exportable), `CurrentUser\Root`, `CurrentUser\TrustedPublisher` |
| Public cert file | `build\signing\WallpaperAI-CodeSigning.cer` |

If the certificate is later replaced with `-Force`, the thumbprint/validity
change; use the script output or the inspection commands above as the source
of truth.

---

## 2. Signing and verifying with `scripts\sign.ps1`

```powershell
# Default: staged dist executables + dist\WallpaperAI-Setup.exe if present
.\scripts\sign.ps1

# Staged dist executables only (no installer)
.\scripts\sign.ps1 -Dist

# Only the installer (e.g. after building it separately with ISCC.exe)
.\scripts\sign.ps1 -Installer

# Explicit files; comma-separated lists also work with powershell -File
.\scripts\sign.ps1 -Paths C:\temp\a.exe,C:\temp\b.exe

# Verify without signing
.\scripts\sign.ps1 -VerifyOnly -Dist
.\scripts\sign.ps1 -VerifyOnly -Installer

# Availability probe for scripts/CI: exit 0 only if cert + signtool resolve
.\scripts\sign.ps1 -Check
```

Default target list (`-Dist` or no target flags):

- `dist\WallpaperAI\WallpaperAI.exe`
- `dist\WallpaperAI\WallpaperAIService.exe`
- `dist\WallpaperAI\WallpaperAIUserAgent.exe`
- `dist\WallpaperAI\WallpaperAIInferenceWorker.exe`
- `dist\WallpaperAI\tools\wai-cli.exe` (if present)
- `dist\WallpaperAI-Setup.exe` (if present; included by default or with
  `-IncludeInstaller`)

`-Installer` signs/verifies only `dist\WallpaperAI-Setup.exe`.

### Parameters

| Parameter | Meaning |
| --- | --- |
| `-Paths <string[]>` | Explicit file path(s) to sign/verify. |
| `-Dist` | Select the staged `dist\WallpaperAI` executables (not the installer unless `-IncludeInstaller` is also passed). |
| `-Installer` | Select only `dist\WallpaperAI-Setup.exe`. |
| `-IncludeInstaller` | Also include `dist\WallpaperAI-Setup.exe` when it exists (with `-Dist` or default targets). |
| `-Thumbprint <sha1>` | Certificate thumbprint in `Cert:\CurrentUser\My`. Overrides env vars and auto-detection. |
| `-PfxPath <file>` | PFX/P12 file. Highest precedence. Password from `-PfxPassword` or `WALLPAPERAI_SIGN_PFX_PASSWORD`. |
| `-PfxPassword <secret>` | PFX password as `SecureString` or plain string. Never printed/logged. |
| `-Subject <dn>` | Subject used for auto-selection from `Cert:\CurrentUser\My`. Default: env `WALLPAPERAI_SIGN_SUBJECT` or `CN=Wallpaper AI`. A wanted RDN subset matches, so `CN=Wallpaper AI` matches `CN=Wallpaper AI, O=Wallpaper AI`. |
| `-TimestampUrl <url>` | RFC 3161 timestamp URL. Default `http://timestamp.digicert.com`. |
| `-NoTimestamp` | Sign without timestamping (cannot be combined with `-RequireTimestamp`). |
| `-RequireTimestamp` | Fail instead of falling back to an untimestamped signature when the timestamp server fails (cannot be combined with `-NoTimestamp`). |
| `-VerifyOnly` | Do not sign; verify existing signatures only. If `-Thumbprint` is supplied, the signer must match it. |
| `-SkipMissing` | Explicitly accept skipping missing targets (already the default for optional/requested targets). Cannot be combined with `-StrictPaths`. |
| `-StrictPaths` | Fail if any requested target file is missing instead of warning and skipping. |
| `-Check` | Print one line `Signing available: ...` (exit 0) or `Signing unavailable: ...` (exit 1). Does not sign anything or print secrets. |
| `-TimeoutSeconds <n>` | Per-`signtool.exe` timeout, default 60 seconds. |

### Environment variables

| Variable | Purpose |
| --- | --- |
| `WALLPAPERAI_SIGN_PFX` | PFX path when `-PfxPath` is not given (lower precedence than `-Thumbprint`/`WALLPAPERAI_SIGN_THUMBPRINT`). |
| `WALLPAPERAI_SIGN_PFX_PASSWORD` | Password for `-PfxPath` / `WALLPAPERAI_SIGN_PFX`. Prefer this over command-line passwords so the secret is not in shell history. |
| `WALLPAPERAI_SIGN_THUMBPRINT` | Thumbprint in `Cert:\CurrentUser\My` when `-Thumbprint` is not given. |
| `WALLPAPERAI_SIGN_SUBJECT` | Subject used for auto-selection when `-Subject` is not given. |
| `SIGNTOOL_EXE` | Explicit path to `signtool.exe`. If set to a missing file the script fails instead of falling back. |

### Certificate resolution order

1. `-PfxPath` (password from `-PfxPassword` or `WALLPAPERAI_SIGN_PFX_PASSWORD`).
2. `-Thumbprint` or `WALLPAPERAI_SIGN_THUMBPRINT` (in `Cert:\CurrentUser\My`).
3. `WALLPAPERAI_SIGN_PFX` (password from `WALLPAPERAI_SIGN_PFX_PASSWORD`).
4. Auto-detected certificate in `Cert:\CurrentUser\My`: matching subject,
   private key, Code Signing EKU, currently valid, not `CA=true`; if several
   match, the one valid longest is used.
5. Otherwise the script fails with guidance to run
   `scripts\create-signing-cert.ps1` or supply a certificate.

For an explicit certificate, the script checks private key, expiry and EKU; a
certificate with `BasicConstraints CA=true` is rejected with an explanation
because Authenticode cannot verify files signed directly by a CA certificate.

### `signtool.exe` lookup

1. `SIGNTOOL_EXE` if set (must exist).
2. Newest `C:\Program Files (x86)\Windows Kits\10\bin\<version>\x64\signtool.exe`
   (also checks `C:\Program Files\Windows Kits\10\bin`), sorted by version
   descending. On this machine that is `10.0.28000.0\x64\signtool.exe`.
3. `signtool.exe` from `PATH`.

Each `.exe` is signed with `/fd sha256` (SHA-256 Authenticode digest).

### Timestamping and offline fallback

By default `signtool sign` is invoked with:

```text
/tr <TimestampUrl> /td sha256
```

i.e. RFC 3161 timestamping with SHA-256. If the timestamp request fails or
times out (offline network, blocked port, timestamp server down), the script:

- warns with the server output and retries the same file **without** a
  timestamp (so offline builds still produce verifiable signatures);
- fails immediately if `-RequireTimestamp` is set;
- skips timestamping entirely with `-NoTimestamp`.

A timestamp proves when the file was signed; it lets a signature remain valid
after the signing certificate expires. For a public release in CI, use
`-RequireTimestamp` so an unnoticed network failure cannot publish an
untimestamped build. Timestamping uses the same `-TimeoutSeconds` limit (60 s
by default) so it cannot hang indefinitely.

### Verification performed

For every signed/target file the script checks:

1. `Get-AuthenticodeSignature` → `Status` must be `Valid` (signer certificate,
   timestamp and trust are evaluated by WinVerifyTrust).
2. The signer certificate thumbprint must match the selected certificate
   (for `-VerifyOnly` only when `-Thumbprint` is given).
3. `X509Chain.Build()` for the signer certificate with
   `RevocationMode = NoCheck` → chain builds with no status flags. Revocation
   is skipped here because a local self-signed certificate has no CRL/OCSP
   endpoint; WinVerifyTrust (`Status = Valid`) remains the authority for the
   complete signature.
4. `signtool verify /pa` (Default Authenticode policy) → exit code 0. There is
   no fallback that ignores this check; a failure is reported and the script
   exits non-zero.

The summary prints, per file: signer subject, thumbprint, signature status,
whether an RFC 3161 timestamp is present, `signtool /pa` and chain results,
final size and modification time, plus any error messages. The script exits 0
only if all files sign and verify; any failure exits 1.

### Manual verification commands

```powershell
Get-AuthenticodeSignature .\dist\WallpaperAI\WallpaperAI.exe |
    Format-List Status, StatusMessage, SignerCertificate, TimeStamperCertificate

& 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.28000.0\x64\signtool.exe' verify /pa /v .\dist\WallpaperAI\WallpaperAI.exe
# Expected: exit code 0 and "Successfully verified"

.\scripts\sign.ps1 -VerifyOnly -Dist
.\scripts\sign.ps1 -VerifyOnly -Installer
```

`signtool verify /pa` prints `The signature is timestamped: ...` for
timestamped files. Without a timestamp it still verifies the signature, and
`Timestamped` will be `False` in the `scripts\sign.ps1` summary.

---

## 3. Integration with `scripts\build.ps1`

`scripts\build.ps1` signs automatically at the packaging stage:

1. After staging `dist\WallpaperAI` (all Rust executables, `tools\wai-cli.exe`,
   engines, docs, redist) and **before** compiling the installer, it runs
   `scripts\sign.ps1 -Check`. If signing is available it runs
   `scripts\sign.ps1 -Dist`; signing or verification failure aborts the build
   (non-zero exit). If no certificate or `signtool.exe` is available, it
   prints a clear warning that binaries will be unsigned and continues, so
   contributors without a certificate can still build.
2. After `ISCC.exe` compiles `dist\WallpaperAI-Setup.exe`, it runs
   `scripts\sign.ps1 -Installer` and aborts the build on failure.
3. With `-SkipSign`, no certificate probe, signing, or signing warnings are
   performed (except a short note when the installer is not signed).

The normal release command signs the staged executables even with
`-SkipInstaller`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -Command "& .\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests -SkipInstaller *> build-last.log"
ISCC.exe installer\WallpaperAI.iss
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\sign.ps1 -Installer
```

Or let `build.ps1` do everything including the installer signing:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests
```

`build.ps1` passes the environment to `scripts\sign.ps1`, so
`WALLPAPERAI_SIGN_THUMBPRINT`, `WALLPAPERAI_SIGN_PFX`,
`WALLPAPERAI_SIGN_PFX_PASSWORD`, `WALLPAPERAI_SIGN_SUBJECT`, `SIGNTOOL_EXE`
work for automatic builds too. The local certificate created by
`create-signing-cert.ps1` is detected automatically without any variables.

Notes:

- Only the project's own Rust executables and the Wallpaper AI installer are
  signed. Third-party files inside `dist\WallpaperAI\redist\` (for example
  `MicrosoftEdgeWebView2Setup.exe`) keep their vendor signature and are never
  re-signed.
- Engine DLLs under `dist\WallpaperAI\engines\` are not Authenticode-signed by
  this workflow.
- `-SkipSign` is only for builds that explicitly want unsigned artifacts.

---

## 4. Using a real certificate

For public distribution, replace the local self-signed certificate with a
commercial Authenticode certificate (OV or EV, from a publicly trusted CA) or
a managed signing service. `scripts\sign.ps1` already supports real
certificates through `signtool.exe`:

### Option A — certificate/HSM key in the current-user store by thumbprint

Install the certificate with its private key (hardware token/HSM drivers or
CNG key storage provider) into `Cert:\CurrentUser\My`, then:

```powershell
$env:WALLPAPERAI_SIGN_THUMBPRINT = '0123456789ABCDEF0123456789ABCDEF01234567'
.\scripts\sign.ps1 -Dist -RequireTimestamp
.\scripts\sign.ps1 -Installer -RequireTimestamp
```

or `.\scripts\sign.ps1 -Thumbprint <sha1> ...`. This is the preferred mode:
the private key never leaves the token/HSM and no password is passed on the
command line. Depending on the CA's KSP, `signtool` may need extra flags
(`/csp`, `/kc`); in that case sign with the vendor's tooling or extend the
argument builder in `scripts\sign.ps1`.

### Option B — PFX file for CI

Store the PFX and its password as CI secrets (never in git), expose them via
environment variables, and run:

```powershell
$env:WALLPAPERAI_SIGN_PFX = 'D:\secrets\wallpaperai-codesign.pfx'
$env:WALLPAPERAI_SIGN_PFX_PASSWORD = '<secret from CI secret store>'
.\scripts\sign.ps1 -Dist -RequireTimestamp -StrictPaths
.\scripts\sign.ps1 -Installer -RequireTimestamp -StrictPaths
```

or explicitly:

```powershell
.\scripts\sign.ps1 -Paths .\dist\WallpaperAI\WallpaperAI.exe -PfxPath D:\secrets\codesign.pfx -PfxPassword (Read-Host -AsSecureString) -RequireTimestamp
```

`-PfxPassword` accepts a `SecureString` or a plain string. Prefer the
environment variable or a `Read-Host -AsSecureString` prompt: a plain string in
a command line may be saved in shell history. `signtool` requires the PFX
password as a command-line argument, so it is briefly visible to the same
user's process listing while `signtool.exe` runs; the script itself never
prints or logs the password and masks it from captured output. Use the store
thumbprint or an HSM/cloud signing service if that is not acceptable.

### Option C — cloud/HSM signing services

Services such as Azure Trusted Signing, DigiCert KeyLocker or SignPath run
signing in the provider's managed HSM and integrate with `signtool` via their
own `dlib`/metadata or CLI. Keep the existing build/sign/dist verification
flow, invoke your provider's signing command instead of the `/sha1` or `/f`
arguments, then run `.\scripts\sign.ps1 -VerifyOnly -Dist` (and `-Installer`)
to verify the result.

### Replacing / removing the local certificate

```powershell
# Replace with a fresh local certificate (new key and thumbprint)
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\create-signing-cert.ps1 -Force

# Remove the local certificate from the current user's stores (no admin)
$tp = '866C4D63DFD4713689D6D5BE6A327C56F1EF3CF5'   # use your actual thumbprint
certutil -user -delstore Root $tp
certutil -user -delstore TrustedPublisher $tp
Remove-Item "Cert:\CurrentUser\My\$tp" -Force
Remove-Item .\build\signing\WallpaperAI-CodeSigning.cer -ErrorAction SilentlyContinue
```

`create-signing-cert.ps1` uses `certutil.exe -user -addstore` for
`CurrentUser\Root` and `CurrentUser\TrustedPublisher`: this works without
administrator rights and without UI; `.NET X509Store.Add()` on the Root store
can block on a hidden confirmation dialog in non-interactive sessions.

### Trusting the local certificate on another PC

Copy only the public `build\signing\WallpaperAI-CodeSigning.cer` to the target
machine and import it for the user (no admin required):

```powershell
certutil -user -addstore Root WallpaperAI-CodeSigning.cer
certutil -user -addstore TrustedPublisher WallpaperAI-CodeSigning.cer
```

Or import it via `certmgr.msc` into **Current User → Trusted Root Certification
Authorities → Certificates** and **Current User → Trusted Publishers →
Certificates**. This only makes sense for machines you control; it is not a
substitute for a publicly trusted certificate for end users.

---

## 5. Troubleshooting

| Symptom | Cause / fix |
| --- | --- |
| `No usable code-signing certificate found` | Run `scripts\create-signing-cert.ps1`, or set `-Thumbprint` / `WALLPAPERAI_SIGN_THUMBPRINT` / `WALLPAPERAI_SIGN_PFX`. |
| `Signing unavailable: ... signtool.exe was not found` | Install the Windows SDK Signing Tools or set `SIGNTOOL_EXE` to `signtool.exe`. |
| `Get-AuthenticodeSignature` reports `UnknownError`, `signtool verify /pa` reports `0x80096019` / `TRUST_E_BASIC_CONSTRAINTS` | The signing certificate has `BasicConstraints CA=true`. Use an end-entity code-signing certificate without CA=true (as created by `create-signing-cert.ps1`). |
| `Get-AuthenticodeSignature` reports `UnknownError` / `UntrustedRoot` and `signtool` says the root is not trusted | The public certificate is not in `Cert:\CurrentUser\Root` (or `LocalMachine\Root`). Run `create-signing-cert.ps1` again or import the `.cer` with `certutil -user -addstore Root <cer>`. |
| `Failed to trust certificate ... in Cert:\CurrentUser\Root` | Import the `.cer` manually with `certutil -user -addstore Root "<cer>"` (or via `certmgr.msc` under Current User), then re-run `create-signing-cert.ps1`; it reuses the existing certificate. |
| `Failed to open PFX ...` | Wrong/missing password or corrupt PFX. Set `-PfxPassword` or `WALLPAPERAI_SIGN_PFX_PASSWORD`; check `-PfxPath`. |
| `Timestamping via ... failed ... retrying without timestamp` | Timestamp server unreachable or rejected the request. Expected offline fallback; use `-RequireTimestamp` to make this fatal instead, or `-NoTimestamp` to skip the attempt. |
| `Signer certificate thumbprint ... does not match expected` | The file is signed by a different certificate than requested; re-sign with the intended certificate. |
| `Missing target file(s) with -StrictPaths` | A requested file does not exist; build/stage it first or drop `-StrictPaths`. |
| `Found certificate(s) ... none is a usable code-signing certificate` from `create-signing-cert.ps1` | Existing same-subject certificate is expired, CA=true, missing private key/EKU. Re-run the script with `-Force`. |

---

## 6. Security notes

- Never commit PFX/P12 files, private keys, passwords or `.cer` private
  material. `build\` is git-ignored; `build\signing\WallpaperAI-CodeSigning.cer`
  contains only the public certificate.
- Avoid passing PFX passwords on shared command lines; use
  `WALLPAPERAI_SIGN_PFX_PASSWORD` from a secret store, `Read-Host -AsSecureString`,
  or a hardware/cloud signing service.
- `scripts\sign.ps1` never prints the PFX password and masks it in captured
  `signtool` output. `scripts\sign.ps1 -Check` resolves the certificate and
  `signtool` only and prints no secret material.
- Verify the final artifacts after signing (`scripts\sign.ps1 -VerifyOnly -Dist`
  and `-Installer`); do not distribute unsigned or failed-verification files.
