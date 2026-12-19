#requires -Version 5.1
<#
.SYNOPSIS
    End-to-end smoke test for Wallpaper AI: starts WallpaperAIService in console
    mode with an isolated data directory, generates real images through the
    inference worker (CPU backend), verifies output files/history, kills the
    worker to verify recovery, and cleans up.

.DESCRIPTION
    Requirements:
      * built binaries in target\<Profile> (cargo build [--release] --workspace
        plus the wai-cli example)
      * a model file in models\ (the script hard-links/copies the first *.gguf)
      * a CPU engine in engines\cpu\

    Exit code 0 = all checks passed, 1 = a check failed.

.PARAMETER Profile
    release (default) or debug.
#>
param(
    [ValidateSet('release', 'debug')]
    [string]$Profile = 'release'
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$bin = Join-Path $Root "target\$Profile"
$svcExe = Join-Path $bin 'WallpaperAIService.exe'
$workerExe = Join-Path $bin 'WallpaperAIInferenceWorker.exe'
$cli = Join-Path $bin 'examples\wai-cli.exe'
foreach ($f in @($svcExe, $workerExe, $cli)) {
    if (-not (Test-Path $f)) { throw "Missing built file: $f. Run scripts\build.ps1 first." }
}
if (-not (Test-Path (Join-Path $Root 'engines\cpu\stable-diffusion.dll'))) {
    throw 'engines\cpu\stable-diffusion.dll not found. Run scripts\build_engine.ps1 -Backends cpu.'
}

$modelSrc = Get-ChildItem -Path (Join-Path $Root 'models') -Filter '*.gguf' -File -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $modelSrc) { throw 'No *.gguf model found in models\. Download one (see docs\MODEL_SUPPORT.md).' }

$dataDir = Join-Path $Root 'build\smoke_data'
if (Test-Path $dataDir) { Remove-Item -Recurse -Force $dataDir }
New-Item -ItemType Directory -Force -Path (Join-Path $dataDir 'models') | Out-Null
try {
    New-Item -ItemType HardLink -Path (Join-Path $dataDir "models\$($modelSrc.Name)") -Target $modelSrc.FullName | Out-Null
} catch {
    Copy-Item $modelSrc.FullName (Join-Path $dataDir "models\$($modelSrc.Name)") -Force
}

$env:WALLPAPER_AI_HOME = $Root
$env:WALLPAPER_AI_DATA_DIR = $dataDir
$env:RUST_LOG = 'info'

$script:Passed = 0
$script:Failed = 0
function Check([string]$Name, [bool]$Condition, [string]$Detail = '') {
    if ($Condition) {
        $script:Passed++
        Write-Host ("  [PASS] $Name" + $(if ($Detail) { " - $Detail" } else { '' })) -ForegroundColor Green
    } else {
        $script:Failed++
        Write-Host ("  [FAIL] $Name" + $(if ($Detail) { " - $Detail" } else { '' })) -ForegroundColor Red
    }
}

$svcOut = Join-Path $Root 'build\smoke_service_stdout.log'
$svcErr = Join-Path $Root 'build\smoke_service_stderr.log'
Remove-Item $svcOut, $svcErr -ErrorAction SilentlyContinue
$svc = Start-Process -FilePath $svcExe -ArgumentList '--console' -PassThru -WindowStyle Hidden -RedirectStandardOutput $svcOut -RedirectStandardError $svcErr
Write-Host "Started service (pid $($svc.Id)) with data dir $dataDir"

function Invoke-Cli {
    param([Parameter(ValueFromRemainingArguments = $true)][string[]]$CliArgs)
    $out = & $cli @CliArgs 2>&1
    return ($out -join "`n")
}

try {
    # 1. Service reachable
    $pong = $null
    for ($i = 0; $i -lt 30; $i++) {
        Start-Sleep -Milliseconds 500
        try { $pong = & $cli ping 2>$null; if ($LASTEXITCODE -eq 0 -and $pong -match 'pong') { break } } catch { }
    }
    Check 'Service answers Ping over the named pipe' ([bool]($pong -match 'pong')) "$pong"

    $status = (Invoke-Cli status) | ConvertFrom-Json
    Check 'Service reports a default model' ($status.status.model_summary -notmatch '^none') $status.status.model_summary

    # 2. Real generation (CPU backend, tiny resolution)
    $gen = (Invoke-Cli generate 'a red apple on a wooden table' --width 64 --height 64 --steps 1 --seed 7 --cfg 7.0 --backend cpu) | ConvertFrom-Json
    $jobId = $gen.job.id
    Check 'GenerateImage queues a job' ([bool]$jobId) "job $jobId"

    $final = $null
    $deadline = (Get-Date).AddSeconds(360)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        $jobs = (Invoke-Cli jobs) | ConvertFrom-Json
        $j = $jobs.jobs | Where-Object { $_.id -eq $jobId } | Select-Object -First 1
        if ($j -and $j.status -in @('completed', 'failed', 'cancelled', 'interrupted')) { $final = $j; break }
    }
    Check 'Job reaches a terminal state' ($null -ne $final) $(if ($final) { "$($final.status)" } else { 'timeout' })
    Check 'Job completed successfully' ($final -and $final.status -eq 'completed') $(if ($final) { "$($final.error)" } else { '' })
    if ($final -and $final.status -eq 'completed') {
        $img = $final.image_path
        Check 'Image file exists' (Test-Path $img) $img
        if (Test-Path $img) {
            $bytes = [System.IO.File]::ReadAllBytes($img)
            $isPng = ($bytes.Length -gt 8 -and $bytes[0] -eq 0x89 -and $bytes[1] -eq 0x50 -and $bytes[2] -eq 0x4E -and $bytes[3] -eq 0x47)
            Check 'Image is a non-trivial PNG file' ($isPng -and $bytes.Length -gt 500) "$($bytes.Length) bytes"
        }
        Check 'Job recorded elapsed time' ($final.elapsed_ms -gt 0) "$($final.elapsed_ms) ms"
    }

    $hist = (Invoke-Cli history) | ConvertFrom-Json
    $h = $hist.items | Where-Object { $_.job_id -eq $jobId } | Select-Object -First 1
    Check 'History contains the job' ($null -ne $h) $(if ($h) { "id $($h.id), status $($h.status), backend $($h.backend)" } else { '' })

    # 3. Worker crash -> service survives, RestartWorker respawns a working worker
    $st = (Invoke-Cli status) | ConvertFrom-Json
    $wpid = $st.status.worker.pid
    Check 'Inference worker process is running' ([bool]$wpid) "pid $wpid"
    if ($wpid) {
        Stop-Process -Id $wpid -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 2
    }
    $pong2 = & $cli ping 2>$null
    Check 'Service stays alive after worker is killed' ([bool]($pong2 -match 'pong')) "$pong2"
    $rw = Invoke-Cli restart-worker
    Check 'RestartWorker request is accepted' ($rw -match 'ok') $rw

    $gen2 = (Invoke-Cli generate 'a blue ceramic cup' --width 64 --height 64 --steps 1 --seed 11 --cfg 7.0 --backend cpu) | ConvertFrom-Json
    $jobId2 = $gen2.job.id
    $final2 = $null
    $deadline = (Get-Date).AddSeconds(360)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        $jobs = (Invoke-Cli jobs) | ConvertFrom-Json
        $j = $jobs.jobs | Where-Object { $_.id -eq $jobId2 } | Select-Object -First 1
        if ($j -and $j.status -in @('completed', 'failed', 'cancelled', 'interrupted')) { $final2 = $j; break }
    }
    Check 'Generation succeeds after worker crash + restart' ($final2 -and $final2.status -eq 'completed') $(if ($final2) { "$($final2.status) $($final2.error)" } else { 'timeout' })

    $status = (Invoke-Cli status) | ConvertFrom-Json
    Check 'Status reports service uptime and worker state' ($status.status.uptime_secs -gt 0 -and [bool]$status.status.service_host) "$($status.status.service_host), uptime $($status.status.uptime_secs)s"
} finally {
    if ($svc -and -not $svc.HasExited) {
        Stop-Process -Id $svc.Id -Force -ErrorAction SilentlyContinue
    }
    Get-Process -Name 'WallpaperAIInferenceWorker' -ErrorAction SilentlyContinue | Where-Object {
        try { $_.Path -like "$Root*" } catch { $false }
    } | Stop-Process -Force -ErrorAction SilentlyContinue
}

Write-Host ""
Write-Host "Smoke test result: $($script:Passed) passed, $($script:Failed) failed" -ForegroundColor $(if ($script:Failed -eq 0) { 'Green' } else { 'Red' })
if ($script:Failed -eq 0) { exit 0 } else { exit 1 }
