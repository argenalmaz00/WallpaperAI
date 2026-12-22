#requires -Version 5.1
<#
.SYNOPSIS
    Installs the Wallpaper AI application from a staged dist\WallpaperAI folder
    (binaries + inference engines + docs/tools). Models are never included.

.DESCRIPTION
    Run from an elevated PowerShell prompt. This is the script-based alternative
    to WallpaperAI-Setup.exe for installing a prepared build:

      1. copies the four executables, engines\ (CPU/CUDA/Vulkan that are present),
         tools\wai-cli.exe and README/LICENSE to -InstallDir;
      2. never copies model files (models are imported by the user in the app);
      3. creates Start Menu (and optional Desktop) shortcuts unless -NoShortcuts,
         stamps the Start Menu shortcut with the AppUserModelID used by native
         Windows toast notifications and registers the current user's toast
         identity (the agent repeats this per user at startup);
      4. calls scripts\create-backend-service.ps1, which registers the
         WallpaperAIService Windows service, the Application Event Log source,
         the machine-wide auto-start entries for every user and the data folders,
         then starts the service.

    Running clients are stopped before files are replaced. User data
    (shared data in %ProgramData%\WallpaperAI and generated images in Pictures\Wallpaper AI) are kept across upgrades.

    The GUI (WallpaperAI.exe) is a Tauri 2 application and needs the Microsoft
    Edge WebView2 Runtime. If the runtime is missing, the script runs the
    Evergreen bootstrapper (redist\MicrosoftEdgeWebView2Setup.exe) with
    /silent /install; the runtime is never removed on uninstall.

.PARAMETER SourceDir
    Prepared distribution folder. Defaults to <repo>\dist\WallpaperAI.

.PARAMETER InstallDir
    Target folder. Defaults to %ProgramFiles%\WallpaperAI.

.PARAMETER NoStart
    Register the service but do not start it.

.PARAMETER NoAutostart
    Do not add the HKLM Run auto-start entries for the desktop clients.

.PARAMETER NoShortcuts
    Do not create Start Menu / Desktop shortcuts.

.EXAMPLE
    .\scripts\install-app.ps1
    .\scripts\install-app.ps1 -SourceDir D:\builds\WallpaperAI -InstallDir "C:\Program Files\WallpaperAI"
#>
param(
    [string]$SourceDir,
    [string]$InstallDir = (Join-Path $env:ProgramFiles 'WallpaperAI'),
    [switch]$NoStart,
    [switch]$NoAutostart,
    [switch]$NoShortcuts
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $p = New-Object Security.Principal.WindowsPrincipal($id)
    return $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
if (-not (Test-Admin)) {
    throw 'This script must be run from an elevated (Administrator) PowerShell prompt.'
}

if (-not $SourceDir) { $SourceDir = Join-Path $Root 'dist\WallpaperAI' }
if (-not (Test-Path (Join-Path $SourceDir 'WallpaperAIService.exe'))) {
    throw "WallpaperAIService.exe not found in '$SourceDir'. Build/stage the app first (scripts\build.ps1) or pass -SourceDir."
}
$required = @(
    'WallpaperAI.exe',
    'WallpaperAIService.exe',
    'WallpaperAIUserAgent.exe',
    'WallpaperAIInferenceWorker.exe',
    'engines\cpu\stable-diffusion.dll'
)
foreach ($rel in $required) {
    if (-not (Test-Path (Join-Path $SourceDir $rel))) {
        throw "Required file missing from distribution: $(Join-Path $SourceDir $rel)"
    }
}

$srcFull = [System.IO.Path]::GetFullPath($SourceDir).TrimEnd('\')
$dstFull = [System.IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
if ($srcFull -ieq $dstFull) { throw 'SourceDir and InstallDir must be different folders.' }

Write-Host "Installing Wallpaper AI from: $srcFull"
Write-Host "Install folder: $dstFull"

# ---- Microsoft Edge WebView2 Runtime (required by the Tauri 2 GUI) ----
function Test-WebView2Installed {
    $guid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $keys = @(
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$guid",
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$guid",
        "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$guid"
    )
    foreach ($key in $keys) {
        $pv = (Get-ItemProperty -Path $key -Name 'pv' -ErrorAction SilentlyContinue).pv
        if ($pv -and $pv -ne '0.0.0.0') { return $true }
    }
    return $false
}
if (-not (Test-WebView2Installed)) {
    $bootstrappers = @(
        (Join-Path $srcFull 'redist\MicrosoftEdgeWebView2Setup.exe'),
        (Join-Path $Root 'installer\redist\MicrosoftEdgeWebView2Setup.exe')
    )
    $bootstrapper = $bootstrappers | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($bootstrapper) {
        Write-Host "WebView2 Runtime is missing; installing from $bootstrapper ..."
        Start-Process -FilePath $bootstrapper -ArgumentList '/silent', '/install' -Wait -WindowStyle Hidden
    }
    if (-not (Test-WebView2Installed)) {
        throw 'Microsoft Edge WebView2 Runtime is required. Install the Evergreen WebView2 Runtime from Microsoft (or place MicrosoftEdgeWebView2Setup.exe in redist\) and run install-app.ps1 again.'
    }
    Write-Host 'WebView2 Runtime installed.'
} else {
    Write-Host 'WebView2 Runtime: already installed.'
}

# ---- Stop running backend/clients so files can be replaced ----
& sc.exe stop WallpaperAIService 2>$null | Out-Null
for ($i = 0; $i -lt 40; $i++) {
    $s = Get-Service WallpaperAIService -ErrorAction SilentlyContinue
    if (-not $s -or $s.Status -eq 'Stopped') { break }
    Start-Sleep -Milliseconds 250
}
foreach ($proc in @('WallpaperAI', 'WallpaperAIUserAgent')) {
    Get-Process -Name $proc -ErrorAction SilentlyContinue | ForEach-Object {
        try { $_.Kill() } catch { }
    }
    for ($i = 0; $i -lt 25; $i++) {
        if (-not (Get-Process -Name $proc -ErrorAction SilentlyContinue)) { break }
        Start-Sleep -Milliseconds 200
    }
}
# The service process may take a moment to release its executable after stop.
Start-Sleep -Milliseconds 400

# ---- Copy application files (never models) ----
New-Item -ItemType Directory -Force -Path $dstFull | Out-Null
foreach ($exe in @('WallpaperAI.exe', 'WallpaperAIService.exe', 'WallpaperAIUserAgent.exe', 'WallpaperAIInferenceWorker.exe')) {
    Copy-Item (Join-Path $srcFull $exe) (Join-Path $dstFull $exe) -Force
}
foreach ($dir in @('engines', 'tools', 'redist')) {
    $from = Join-Path $srcFull $dir
    if (Test-Path $from) {
        # Replace the directory instead of Copy-Item into an existing target:
        # copying a directory onto itself nests it (engines\engines\...) and
        # leaves stale engine DLLs from the previous install in place.
        $to = Join-Path $dstFull $dir
        if (Test-Path $to) { Remove-Item -Recurse -Force $to }
        Copy-Item $from $to -Recurse -Force
    }
}
foreach ($doc in @('README.md', 'LICENSE.txt')) {
    $from = Join-Path $srcFull $doc
    if (Test-Path $from) { Copy-Item $from (Join-Path $dstFull $doc) -Force }
}
# Model files are intentionally never copied: the user imports a compatible
# model in Wallpaper AI (Settings -> Models -> Import model...).

if (-not $NoShortcuts) {
    $shell = New-Object -ComObject WScript.Shell
    $startDir = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Wallpaper AI'
    New-Item -ItemType Directory -Force -Path $startDir | Out-Null
    $startLnk = Join-Path $startDir 'Wallpaper AI.lnk'
    $lnk = $shell.CreateShortcut($startLnk)
    $lnk.TargetPath = Join-Path $dstFull 'WallpaperAI.exe'
    $lnk.WorkingDirectory = $dstFull
    $lnk.IconLocation = (Join-Path $dstFull 'WallpaperAI.exe') + ',0'
    $lnk.Save()
    # WScript.Shell cannot set System.AppUserModel.ID, so let the installed agent
    # stamp the Start Menu shortcut and register the per-user toast identity.
    $agent = Join-Path $dstFull 'WallpaperAIUserAgent.exe'
    if (Test-Path $agent) {
        $regProc = Start-Process -FilePath $agent -ArgumentList ('--register-toast "' + $startLnk + '"') -Wait -PassThru -WindowStyle Hidden
        if ($regProc.ExitCode -ne 0) {
            Write-Host "Warning: toast registration helper exited with code $($regProc.ExitCode)."
        }
    }
    if (Test-Path (Join-Path $env:USERPROFILE 'Desktop')) {
        $desk = $shell.CreateShortcut((Join-Path (Join-Path $env:USERPROFILE 'Desktop') 'Wallpaper AI.lnk'))
        $desk.TargetPath = Join-Path $dstFull 'WallpaperAI.exe'
        $desk.WorkingDirectory = $dstFull
        $desk.IconLocation = (Join-Path $dstFull 'WallpaperAI.exe') + ',0'
        $desk.Save()
    }
    Write-Host 'Start Menu (and Desktop) shortcuts created.'
}

# ---- Register service, Event Log source, autostart and data folders ----
$register = Join-Path $PSScriptRoot 'create-backend-service.ps1'
if (-not (Test-Path $register)) { throw "create-backend-service.ps1 not found next to install-app.ps1" }
$params = @{ InstallDir = $dstFull }
if ($NoStart) { $params['NoStart'] = $true }
if ($NoAutostart) { $params['NoAutostart'] = $true }
& $register @params
if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host ''
Write-Host 'Wallpaper AI is installed. No model was copied: start Wallpaper AI and use'
Write-Host '"Import model..." (or Settings -> Models) to add a compatible .gguf model.'
