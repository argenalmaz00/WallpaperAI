#requires -Version 5.1
<#
.SYNOPSIS
    Builds the stable-diffusion.cpp inference engine for one or more backends
    and stages each build into <repo>\engines\<backend>\.

.DESCRIPTION
    Backends:
      cpu     - always available (GGML_NATIVE=ON, MSVC Release, shared library)
      cuda    - requires the CUDA Toolkit (nvcc) and an NVIDIA GPU driver
      vulkan  - requires the Vulkan SDK (glslc, headers, vulkan-1.lib)

    The engine sources live in inference\stable-diffusion.cpp and are already
    patched (patches\vocab.cpp) so the tokenizer data is loaded at runtime from
    <engine dir>\vocab_data instead of being compiled into one huge translation
    unit. This avoids MSVC fatal error C1060 ("compiler is out of heap space")
    on machines with limited RAM.

    Staging layout (what the service/Rust worker loads):
      engines\<backend>\stable-diffusion.dll
      engines\<backend>\vocab_data\*.bin
      engines\<backend>\sd-cli.exe, sd-server.exe   (diagnostics only)

.PARAMETER Backends
    One or more of: cpu, cuda, vulkan. Default: cpu.

.PARAMETER Jobs
    Parallel compile jobs passed to ninja. Keep at 1-2 on low-memory machines
    (the full CUDA build may need more RAM per translation unit).

.ENVIRONMENT
    WAI_CUDA_ARCHITECTURES  CUDA GPU architectures for the cuda engine (default
                            "89-real;89-virtual" = RTX 40xx Ada + PTX). Examples:
                            "86-real;89-real" (RTX 30xx + 40xx),
                            "75-real;80-real;86-real;89-real".
    WAI_CUDA_CUTLASS        Set to 0/OFF to pass -DSD_CUDA_CUTLASS_PATH= (the
                            upstream switch that disables the CUTLASS/CuTe
                            kernels: cute_attention.cu, i8_*.cu, bf16_gemm.cu).
                            Needed on machines where nvcc/cicc runs out of
                            memory compiling cute_attention.cu (e.g. 8 GB RAM
                            with CUDA 12.9); the engine then uses the ggml
                            CUDA kernels and ggml FlashAttention instead.

.PARAMETER Force
    Rebuild even if build\<backend>\bin\stable-diffusion.dll already exists.

.EXAMPLE
    .\scripts\build_engine.ps1 -Backends cpu
    .\scripts\build_engine.ps1 -Backends cpu,cuda -Jobs 1
#>
param(
    [ValidateSet('cpu', 'cuda', 'vulkan')]
    [string[]]$Backends = @('cpu'),
    [ValidateRange(1, 64)]
    [int]$Jobs = 2,
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$SdDir = Join-Path $Root 'inference\stable-diffusion.cpp'
$VocabData = Join-Path $Root 'build\vocab_data'
$MsvcBat = Join-Path $Root 'scripts\msvc_env.bat'
$EngineOut = Join-Path $Root 'engines'

function Write-Step([string]$Text) { Write-Host "==> $Text" -ForegroundColor Cyan }

function Find-VsDevBat {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path $vswhere) {
        $inst = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($inst) {
            $bat = Join-Path $inst 'VC\Auxiliary\Build\vcvars64.bat'
            if (Test-Path $bat) { return $bat }
        }
    }
    return $null
}

if (-not (Test-Path (Join-Path $SdDir 'CMakeLists.txt'))) {
    throw "stable-diffusion.cpp sources not found in $SdDir. Clone the pinned revision first (see docs\BUILD.md)."
}
if (-not (Test-Path $MsvcBat)) {
    # Generate a portable environment helper if the hard-coded one is missing.
    $vsBat = Find-VsDevBat
    if (-not $vsBat) { throw 'Visual Studio 2022 Build Tools (MSVC x64) were not found.' }
    $vsInst = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $vsBat)))
    $cmakeBin = Join-Path $vsInst 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin'
    $ninjaBin = Join-Path $vsInst 'Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja'
    @(
        '@echo off'
        "call `"$vsBat`" >nul"
        'if errorlevel 1 exit /b 1'
        "set `"PATH=$cmakeBin;$ninjaBin;%PATH%`""
        '%*'
    ) | Set-Content -Path $MsvcBat -Encoding ASCII
}

function Invoke-BuildScript([string]$BatchFile, [string]$WorkDir) {
    Push-Location $WorkDir
    $prevEap = $ErrorActionPreference
    try {
        # Compilers/CMake print progress notes to stderr; in Windows PowerShell
        # 5.1 those become NativeCommandError records, which would abort the
        # script under 'Stop'. Merge stderr into stdout inside cmd and keep
        # this call non-terminating, then decide by the real exit code.
        $ErrorActionPreference = 'Continue'
        & cmd.exe /c "`"$BatchFile`" 2>&1" | ForEach-Object { Write-Host $_ }
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
        Pop-Location
    }
    if ($code -ne 0) { throw "Build command failed with exit code $code (see $BatchFile)" }
}

function Stage-Engine([string]$Backend, [string]$BinDir) {
    $dest = Join-Path $EngineOut $Backend
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    $copied = 0
    foreach ($pattern in @('stable-diffusion.dll', 'sd-cli.exe', 'sd-server.exe', 'ggml*.dll', '*.dll')) {
        foreach ($f in (Get-ChildItem -Path $BinDir -Filter $pattern -File -ErrorAction SilentlyContinue)) {
            $target = Join-Path $dest $f.Name
            if (-not (Test-Path $target) -or (Get-Item $target).LastWriteTimeUtc -lt $f.LastWriteTimeUtc -or $Force) {
                Copy-Item $f.FullName $target -Force
            }
            $copied++
        }
    }
    if (-not (Test-Path (Join-Path $dest 'stable-diffusion.dll'))) {
        throw "stable-diffusion.dll was not produced in $BinDir"
    }
    # Tokenizer data must sit next to stable-diffusion.dll for every backend
    # (the shared vocab.cpp patch loads it at runtime).
    if (-not (Test-Path $VocabData)) {
        throw "vocab_data not found at $VocabData. Run: python scripts\gen_vocab_data.py `"$SdDir`" `"$VocabData`""
    }
    $destVocab = Join-Path $dest 'vocab_data'
    New-Item -ItemType Directory -Force -Path $destVocab | Out-Null
    Copy-Item (Join-Path $VocabData '*.bin') $destVocab -Force
    Write-Host ("    staged {0} ({1} files)" -f $dest, $copied) -ForegroundColor DarkGray
}

foreach ($b in $Backends) {
    $buildDir = Join-Path $SdDir "build\$b"
    $binDir = Join-Path $buildDir 'bin'
    $dll = Join-Path $binDir 'stable-diffusion.dll'

    if ((Test-Path $dll) -and -not $Force) {
        Write-Step "Engine '$b' already built ($dll); staging existing build (use -Force to rebuild)"
        Stage-Engine $b $binDir
        continue
    }

    Write-Step "Configuring engine '$b' in $buildDir"
    New-Item -ItemType Directory -Force -Path $buildDir | Out-Null
    $cfgArgs = @(
        '-G', 'Ninja',
        "-DCMAKE_BUILD_TYPE=Release",
        "-DSD_BUILD_SHARED_LIBS=ON",
        "-DSD_BUILD_EXAMPLES=ON",
        "-DSD_BUILD_PCH=ON",
        "-DGGML_OPENMP=ON",
        "-DGGML_CCACHE=OFF",
        "-DSD_OPENSSL=OFF"
    )
    switch ($b) {
        'cpu' {
            $cfgArgs += @('-DGGML_NATIVE=ON', '-DSD_CUDA=OFF', '-DSD_VULKAN=OFF')
        }
        'cuda' {
            if (-not $env:CUDA_PATH -and -not (Get-Command nvcc -ErrorAction SilentlyContinue)) {
                Write-Warning "CUDA Toolkit not detected (CUDA_PATH / nvcc missing). CMake will fail; install CUDA Toolkit first."
            }
            # ggml's own default is `native` (needs a CUDA device at configure
            # time) or a ~10-architecture list (including Blackwell) that takes
            # hours to compile. Build for Ada (RTX 40xx: 89-real) plus PTX
            # (89-virtual, forward compatible) unless overridden, e.g.
            # WAI_CUDA_ARCHITECTURES="86-real;89-real".
            $cudaArch = if ($env:WAI_CUDA_ARCHITECTURES) { $env:WAI_CUDA_ARCHITECTURES } else { '89-real;89-virtual' }
            $cfgArgs += @('-DSD_CUDA=ON', '-DSD_VULKAN=OFF', '-DGGML_CUDA_FA=ON', "-DCMAKE_CUDA_ARCHITECTURES=$cudaArch")
            # CMake defaults CUDA to the static runtime (cudart_static.lib). The
            # shared library also links the CUDA driver API and cublas, which
            # bring in cudart.lib; mixing both produces LNK2005 duplicate
            # symbols. Use the dynamic runtime (cudart64_12.dll), which is
            # copied next to the engine below and shipped with it.
            $cfgArgs += '-DCMAKE_CUDA_RUNTIME_LIBRARY=Shared'
            # Upstream's CUTLASS/CuTe sources (cute_attention.cu etc.) are huge
            # template units that can exhaust nvcc's front end (catastrophic
            # error: out of memory) on an 8 GB build machine. The upstream
            # option accepts an empty path to disable them; ggml CUDA kernels
            # and ggml FlashAttention remain.
            if ($env:WAI_CUDA_CUTLASS -match '^(0|off|false|no)$') {
                $cfgArgs += '-DSD_CUDA_CUTLASS_PATH='
            }
        }
        'vulkan' {
            if (-not $env:VULKAN_SDK) {
                Write-Warning "VULKAN_SDK is not set. Install the Vulkan SDK (which provides glslc) first."
            }
            $cfgArgs += @('-DSD_VULKAN=ON', '-DSD_CUDA=OFF')
        }
    }
    $quoted = ($cfgArgs | ForEach-Object { if ($_ -match '[\s;]') { '"' + $_ + '"' } else { $_ } }) -join ' '
    $configureBat = Join-Path $buildDir '_configure.bat'
    $buildBat = Join-Path $buildDir '_build.bat'
    @(
        '@echo off',
        "call `"$(Join-Path $Root 'scripts\msvc_env.bat')`"",
        'if errorlevel 1 exit /b 1',
        "cmake -S `"$SdDir`" -B `"$buildDir`" $quoted",
        'if errorlevel 1 exit /b 2',
        "cmake --build `"$buildDir`" --parallel $Jobs --target sd-cli sd-server",
        'if errorlevel 1 exit /b 3'
    ) | Set-Content -Path $configureBat -Encoding ASCII

    Write-Step "Building engine '$b' with $Jobs parallel job(s) (this can take a long time)"
    Invoke-BuildScript $configureBat $buildDir
    Remove-Item $configureBat, $buildBat -ErrorAction SilentlyContinue

    # CUDA runtime DLLs needed beside the engine on machines without a Toolkit.
    if ($b -eq 'cuda' -and $env:CUDA_PATH) {
        $cudaBin = Join-Path $env:CUDA_PATH 'bin'
        foreach ($pat in @('cudart64_*.dll', 'cublas64_*.dll', 'cublasLt64_*.dll')) {
            foreach ($f in (Get-ChildItem -Path $cudaBin -Filter $pat -File -ErrorAction SilentlyContinue)) {
                Copy-Item $f.FullName (Join-Path $binDir $f.Name) -Force
            }
        }
    }

    Stage-Engine $b $binDir
}

Write-Step 'Engine build/staging complete.'
