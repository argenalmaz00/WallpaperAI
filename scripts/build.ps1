#requires -Version 5.1
<#
.SYNOPSIS
    One-shot build script for Wallpaper AI (Rust workspace + stable-diffusion.cpp
    engine staging + tests + Inno Setup package).

.DESCRIPTION
    Steps:
      1. Verify build tools (Rust/Cargo, CMake/Ninja or MSVC, Python, Inno Setup).
      2. Detect available inference backends (CPU / CUDA / Vulkan).
      3. Build or stage the C++ engine(s) into engines\<backend>\.
      4. Build the Rust workspace in release mode (service, worker, agent, Tauri 2
         GUI, CLI). The GUI is a Tauri 2 + WebView2 application whose HTML/CSS/JS
         frontend (crates\wallpaper-gui\webui) is embedded into WallpaperAI.exe;
         no Node.js or bundler is needed. Tauri 2 requires Rust 1.92 or newer.
      5. Run Rust unit tests and the integration smoke test script.
      6. Stage dist\WallpaperAI and compile installer\WallpaperAI.iss into
         dist\WallpaperAI-Setup.exe. If installer\redist\MicrosoftEdgeWebView2Setup.exe
         (the Evergreen WebView2 bootstrapper) is present it is staged into
         redist\ so the installer can add the WebView2 Runtime when missing.
      7. Authenticode-sign and verify the staged executables (and the installer
         after ISCC compiles it) with scripts\sign.ps1 when a code-signing
         certificate is available (local Cert:\CurrentUser\My certificate from
         scripts\create-signing-cert.ps1, or WALLPAPERAI_SIGN_THUMBPRINT /
         WALLPAPERAI_SIGN_PFX). If no certificate/signtool is available the
         build prints a warning and continues with unsigned binaries. Signing
         failures abort the build. See docs\SIGNING.md.

    CUDA/Vulkan are optional: a CPU-only build never requires the CUDA Toolkit
    or the Vulkan SDK.

.PARAMETER Backends
    Engine backends to build/stage: cpu (default), cuda, vulkan.

.PARAMETER SkipEngine
    Do not build/stage C++ engines (use already staged engines\<backend>\).

.PARAMETER SkipTests
    Do not run cargo test / tests\smoke.ps1.

.PARAMETER SkipInstaller
    Do not compile the Inno Setup installer.

.PARAMETER SkipSmoke
    Run unit tests but skip the slower integration smoke test (real generation).

.PARAMETER SkipSign
    Do not Authenticode-sign the staged executables or the installer. By default
    build.ps1 signs them when a signing certificate and signtool.exe are
    available (set WALLPAPERAI_SIGN_THUMBPRINT / WALLPAPERAI_SIGN_PFX or run
    scripts\create-signing-cert.ps1 once; see docs\SIGNING.md).

.PARAMETER Jobs
    Parallel compile jobs for ninja (default 2; use 1 on low-RAM machines).

.EXAMPLE
    .\scripts\build.ps1
    .\scripts\build.ps1 -Backends cpu,cuda -Jobs 1
    .\scripts\build.ps1 -SkipEngine -SkipTests -SkipInstaller
#>
param(
    [ValidateSet('cpu', 'cuda', 'vulkan')]
    [string[]]$Backends = @('cpu'),
    [switch]$SkipEngine,
    [switch]$SkipTests,
    [switch]$SkipInstaller,
    [switch]$SkipSmoke,
    [switch]$SkipSign,
    [ValidateRange(1, 64)]
    [int]$Jobs = 2,
    [switch]$DebugBuild
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
$script:Failures = New-Object System.Collections.Generic.List[string]

function Write-Step([string]$Text) { Write-Host "`n==> $Text" -ForegroundColor Cyan }
function Write-Ok([string]$Text) { Write-Host "    [ok] $Text" -ForegroundColor Green }
function Write-Warn2([string]$Text) { Write-Host "    [warn] $Text" -ForegroundColor Yellow }

# Windows PowerShell 5.1 turns native stderr lines (cargo warnings, compiler
# notes) into terminating errors when $ErrorActionPreference is 'Stop'. Run
# external tools with stderr merged into host output and decide by exit code.
function Invoke-External {
    param([Parameter(Mandatory)][string]$FilePath, [string[]]$Arguments = @())
    $prev = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        & $FilePath @Arguments 2>&1 | ForEach-Object { Write-Host $_ }
        return $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prev
    }
}

# Runs scripts\sign.ps1 in a child Windows PowerShell process so its exit code
# and strict error handling stay isolated from this build script.
function Invoke-SignScript {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $signScript = Join-Path $Root 'scripts\sign.ps1'
    if (-not (Test-Path -LiteralPath $signScript)) { throw "Missing signing script: $signScript" }
    $allArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $signScript) + $Arguments
    return (Invoke-External 'powershell' $allArgs)
}

# Quiet availability probe: scripts\sign.ps1 -Check exits 0 when both a
# certificate and signtool.exe can be resolved, 1 otherwise.
function Test-SigningAvailable {
    $signScript = Join-Path $Root 'scripts\sign.ps1'
    if (-not (Test-Path -LiteralPath $signScript)) {
        return [pscustomobject]@{ Available = $false; Message = 'scripts\sign.ps1 not found' }
    }
    $prev = $ErrorActionPreference
    $output = @()
    $code = 1
    try {
        $ErrorActionPreference = 'Continue'
        $output = @(& powershell -NoProfile -ExecutionPolicy Bypass -File $signScript -Check 2>&1 | ForEach-Object { [string]$_ })
        $code = $LASTEXITCODE
    } catch {
        $output = @($_.Exception.Message)
        $code = 1
    } finally {
        $ErrorActionPreference = $prev
    }
    $text = (($output | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }) -join ' ').Trim()
    return [pscustomobject]@{ Available = ($code -eq 0); Message = $text }
}

function Find-Iscc {
    $candidates = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    )
    foreach ($c in $candidates) { if ($c -and (Test-Path $c)) { return $c } }
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

# ---------------------------------------------------------------------------
# 1. Tool checks
# ---------------------------------------------------------------------------
Write-Step 'Checking build tools'

$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargo) { throw 'cargo was not found in PATH. Install Rust (https://rustup.rs) with the MSVC toolchain.' }
$rustc = Get-Command rustc -ErrorAction SilentlyContinue
Write-Ok ("cargo: " + (& cargo --version 2>$null))
if ($rustc) {
    $rv = (& rustc --version 2>$null)
    Write-Ok ("rustc: " + $rv)
    if ("$rv" -match 'rustc (\d+)\.(\d+)') {
        $rMajor = [int]$Matches[1]; $rMinor = [int]$Matches[2]
        if ($rMajor -lt 1 -or ($rMajor -eq 1 -and $rMinor -lt 92)) {
            Write-Warn2 'Tauri 2 requires Rust 1.92 or newer; run: rustup update stable'
        }
    }
}

$git = Get-Command git -ErrorAction SilentlyContinue
if ($git) { Write-Ok ("git: " + (& git --version 2>$null)) } else { Write-Warn2 'git not found (only needed to re-clone stable-diffusion.cpp)' }

$vsBat = Join-Path $Root 'scripts\msvc_env.bat'
$vsDetected = $false
if (Test-Path $vsBat) { $vsDetected = $true }
else {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path $vswhere) {
        $inst = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($inst) { $vsDetected = $true; Write-Ok "MSVC: $inst" }
    }
}
if ($vsDetected) { Write-Ok 'MSVC C++ compiler / CMake / Ninja: available (Visual Studio Build Tools)' }
else { Write-Warn2 'MSVC C++ compiler not found (required to build the inference engine)' }

$python = Get-Command python -ErrorAction SilentlyContinue
if ($python) { Write-Ok ("python (build-time helper): " + (& python --version 2>&1)) } else { Write-Warn2 'python not found (only needed by scripts\gen_vocab_data.py)' }

$iscc = Find-Iscc
if ($iscc) { Write-Ok "Inno Setup compiler: $iscc" } else { Write-Warn2 'ISCC.exe (Inno Setup 6) not found; installer packaging will be skipped' }

# ---------------------------------------------------------------------------
# 2. Backend detection
# ---------------------------------------------------------------------------
Write-Step 'Detecting available inference backends'
$gpus = @()
try { $gpus = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | Select-Object -ExpandProperty Name) } catch { }
if ($gpus.Count -gt 0) { Write-Ok ("GPU(s): " + ($gpus -join '; ')) } else { Write-Warn2 'No GPU reported by WMI' }

$hasNvcc = [bool](Get-Command nvcc -ErrorAction SilentlyContinue)
$cudaPath = $env:CUDA_PATH
$hasVulkanSdk = [bool]($env:VULKAN_SDK -or (Get-Command glslc -ErrorAction SilentlyContinue))
$hasVulkanRuntime = Test-Path (Join-Path $env:SystemRoot 'System32\vulkan-1.dll')
Write-Ok ("CPU backend:    always available (MSVC Release build)")
Write-Ok ("CUDA toolchain: " + $(if ($hasNvcc -or $cudaPath) { 'available' } else { 'not found (CUDA engine cannot be built here)' }))
Write-Ok ("Vulkan SDK:     " + $(if ($hasVulkanSdk) { 'available' } else { 'not found (Vulkan engine cannot be built here)' }) + "; vulkan-1.dll runtime: " + $(if ($hasVulkanRuntime) { 'present' } else { 'absent' }))

foreach ($b in $Backends) {
    if ($b -eq 'cuda' -and -not ($hasNvcc -or $cudaPath)) { Write-Warn2 "Backend 'cuda' requested but no CUDA Toolkit was detected; the build will likely fail." }
    if ($b -eq 'vulkan' -and -not $hasVulkanSdk) { Write-Warn2 "Backend 'vulkan' requested but the Vulkan SDK was not detected; the build will likely fail." }
    if ($b -ne 'cpu') {
        $exists = Test-Path (Join-Path $Root "inference\stable-diffusion.cpp\build\$b\bin\stable-diffusion.dll")
        if (-not $exists) { Write-Warn2 "Backend '$b' was not pre-built; it will be compiled now." }
    }
}

# ---------------------------------------------------------------------------
# 3. C++ inference engine
# ---------------------------------------------------------------------------
if (-not $SkipEngine) {
    Write-Step 'Building / staging the inference engine'
    & (Join-Path $Root 'scripts\build_engine.ps1') -Backends $Backends -Jobs $Jobs
    if ($LASTEXITCODE -ne 0) { throw "build_engine.ps1 failed with exit code $LASTEXITCODE" }
} else {
    Write-Step 'Skipping engine build (-SkipEngine); using staged engines\'
}

$missingEngines = @()
foreach ($b in $Backends) {
    if (-not (Test-Path (Join-Path $Root "engines\$b\stable-diffusion.dll"))) { $missingEngines += $b }
}
if ($missingEngines.Count -gt 0) {
    throw ("Staged engine missing for backend(s): " + ($missingEngines -join ', ') + ". Run scripts\build_engine.ps1 first.")
}
Write-Ok ("Engines staged: " + (($Backends | ForEach-Object { "engines\$_" }) -join ', '))

# ---------------------------------------------------------------------------
# 4. Rust build
# ---------------------------------------------------------------------------
Write-Step 'Building the Rust workspace'
$profile = if ($DebugBuild) { 'debug' } else { 'release' }
$cargoArgs = @('build', '--workspace')
if (-not $DebugBuild) { $cargoArgs += '--release' }
if ((Invoke-External 'cargo' $cargoArgs) -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
$cliArgs = @('build', '-p', 'wallpaper-ipc', '--example', 'wai-cli')
if (-not $DebugBuild) { $cliArgs += '--release' }
if ((Invoke-External 'cargo' $cliArgs) -ne 0) { throw "cargo build (wai-cli) failed with exit code $LASTEXITCODE" }
Write-Ok "Rust binaries built in target\$profile"

# ---------------------------------------------------------------------------
# 5. Tests
# ---------------------------------------------------------------------------
if (-not $SkipTests) {
    Write-Step 'Running Rust unit tests'
    if ((Invoke-External 'cargo' @('test', '--workspace', '--lib')) -ne 0) {
        $script:Failures.Add('cargo test --workspace --lib failed')
    }

    if (-not $SkipSmoke) {
        Write-Step 'Running integration smoke test (real CPU generation via service + CLI)'
        $smoke = Join-Path $Root 'tests\smoke.ps1'
        if (Test-Path $smoke) {
            if ((Invoke-External 'powershell' @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $smoke, '-Profile', $profile)) -ne 0) {
                $script:Failures.Add("tests\\smoke.ps1 failed with exit code $LASTEXITCODE")
            }
        } else {
            Write-Warn2 'tests\smoke.ps1 not found; skipping'
        }
    }
} else {
    Write-Step 'Skipping tests (-SkipTests)'
}

# ---------------------------------------------------------------------------
# 6. Staging + installer
# ---------------------------------------------------------------------------
Write-Step 'Staging dist\WallpaperAI'
$dist = Join-Path $Root 'dist\WallpaperAI'
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$binDir = Join-Path $Root "target\$profile"
foreach ($exe in @('WallpaperAI.exe', 'WallpaperAIService.exe', 'WallpaperAIUserAgent.exe', 'WallpaperAIInferenceWorker.exe')) {
    $src = Join-Path $binDir $exe
    if (-not (Test-Path $src)) { throw "Missing built binary: $src" }
    Copy-Item $src (Join-Path $dist $exe) -Force
}
$toolsDir = Join-Path $dist 'tools'
New-Item -ItemType Directory -Force -Path $toolsDir | Out-Null
$cli = Join-Path $binDir 'examples\wai-cli.exe'
if (Test-Path $cli) { Copy-Item $cli (Join-Path $toolsDir 'wai-cli.exe') -Force }

foreach ($b in $Backends) {
    $srcEngine = Join-Path $Root "engines\$b"
    if (Test-Path $srcEngine) {
        Copy-Item $srcEngine (Join-Path $dist "engines\$b") -Recurse -Force
    }
}
foreach ($doc in @('README.md', 'LICENSE.txt')) {
    $srcDoc = Join-Path $Root "docs\$doc"
    if ($doc -eq 'LICENSE.txt') { $srcDoc = Join-Path $Root 'LICENSE.txt' }
    if (Test-Path $srcDoc) { Copy-Item $srcDoc (Join-Path $dist $doc) -Force }
}
# WebView2 Evergreen bootstrapper (optional): lets the Inno Setup installer add
# the Microsoft Edge WebView2 Runtime on machines where it is missing.
$wv2Bootstrapper = Join-Path $Root 'installer\redist\MicrosoftEdgeWebView2Setup.exe'
if (Test-Path $wv2Bootstrapper) {
    $redistDir = Join-Path $dist 'redist'
    New-Item -ItemType Directory -Force -Path $redistDir | Out-Null
    Copy-Item $wv2Bootstrapper (Join-Path $redistDir 'MicrosoftEdgeWebView2Setup.exe') -Force
    Write-Ok 'Staged WebView2 Evergreen bootstrapper (redist\MicrosoftEdgeWebView2Setup.exe)'
} else {
    Write-Warn2 'installer\redist\MicrosoftEdgeWebView2Setup.exe not found: the installer will require the WebView2 Runtime to be already present. Place the Evergreen bootstrapper there to bundle it.'
}
Write-Ok "dist\WallpaperAI staged ($((Get-ChildItem $dist -Recurse -File | Measure-Object).Count) files)"

# Sign the staged executables before the installer packages them, so the
# installer contains signed binaries and the setup executable can be signed
# afterwards. Signing is best-effort only for availability: a missing
# certificate warns and continues with unsigned binaries, while a signing or
# verification failure aborts the build.
$signAvailable = $false
if ($SkipSign) {
    Write-Step 'Skipping code signing (-SkipSign)'
} else {
    Write-Step 'Checking Authenticode code-signing availability'
    $signProbe = Test-SigningAvailable
    if ($signProbe.Available) {
        $signAvailable = $true
        Write-Ok ($signProbe.Message)
        Write-Step 'Signing staged executables (Authenticode)'
        if ((Invoke-SignScript -Arguments @('-Dist')) -ne 0) {
            throw 'Code signing of staged executables failed (scripts\sign.ps1 -Dist). See the output above and docs\SIGNING.md.'
        }
        Write-Ok 'Staged executables signed and verified'
    } else {
        $why = if ($signProbe.Message) { $signProbe.Message } else { 'scripts\sign.ps1 -Check failed' }
        Write-Warn2 ("Code signing unavailable: " + $why)
        Write-Warn2 'Staged executables and installer will be UNSIGNED.'
        Write-Warn2 'To enable signing run: powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\create-signing-cert.ps1'
        Write-Warn2 'Or configure a real certificate via WALLPAPERAI_SIGN_THUMBPRINT / WALLPAPERAI_SIGN_PFX (see docs\SIGNING.md).'
    }
}

if (-not $SkipInstaller) {
    if ($iscc) {
        Write-Step 'Compiling Windows installer (Inno Setup)'
        if ((Invoke-External $iscc @((Join-Path $Root 'installer\WallpaperAI.iss'))) -ne 0) {
            throw "ISCC failed with exit code $LASTEXITCODE"
        }
        Write-Ok ("Installer: " + (Join-Path $Root 'dist\WallpaperAI-Setup.exe'))
        if ($signAvailable) {
            Write-Step 'Signing installer (Authenticode)'
            if ((Invoke-SignScript -Arguments @('-Installer')) -ne 0) {
                throw 'Code signing of dist\WallpaperAI-Setup.exe failed (scripts\sign.ps1 -Installer). See the output above and docs\SIGNING.md.'
            }
            Write-Ok 'Installer signed and verified'
        } elseif ($SkipSign) {
            Write-Warn2 'Installer was not signed (-SkipSign).'
        } else {
            Write-Warn2 'Installer was not signed (code signing unavailable).'
        }
    } else {
        Write-Warn2 'Inno Setup not installed; skipping WallpaperAI-Setup.exe. Install with: choco install innosetup -y'
    }
}

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------
Write-Step 'Build summary'
if ($script:Failures.Count -eq 0) {
    Write-Host '    All requested build/test steps completed successfully.' -ForegroundColor Green
    exit 0
} else {
    Write-Host '    Some test steps failed:' -ForegroundColor Red
    foreach ($f in $script:Failures) { Write-Host "      - $f" -ForegroundColor Red }
    exit 1
}
