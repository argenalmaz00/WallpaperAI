#requires -Version 5.1
<#
.SYNOPSIS
    Creates the Wallpaper AI backend Windows service and registers auto-start
    for the desktop clients of every user.

.DESCRIPTION
    Run from an elevated PowerShell prompt. This is the single place that
    registers the backend:

      * Windows service "WallpaperAIService" (display name
        "Wallpaper AI Background Service")
      * LocalSystem account, delayed automatic start
      * recovery actions: restart after 5 s, 15 s, 60 s (counter reset after 24 h)
      * Windows Event Log source "WallpaperAIService" in the Application log
        (the service writes every INFO/WARN/ERROR record there as well as to
        its rotating log file and the console)
      * machine-wide HKLM Run entries (they start for every interactive user at
        every logon, including user accounts created after installation):
          - WallpaperAIUserAgent = "<dir>\WallpaperAIUserAgent.exe"
          - WallpaperAI          = "<dir>\WallpaperAI.exe" --autostart
            (the GUI starts hidden; a left click on the tray icon opens it)
      * creates %ProgramData%\WallpaperAI\logs and the current user's
        %LOCALAPPDATA%\WallpaperAI data folders, with ACLs
      * starts the service

    The client processes themselves also create their data folders on first
    run, so a new user profile needs no additional registration.

.PARAMETER InstallDir
    Directory containing WallpaperAIService.exe (and the other binaries).
    Defaults to "%ProgramFiles%\WallpaperAI" when the service is there, or to
    <repo>\target\release for development builds.

.PARAMETER NoAutostart
    Do not write the HKLM Run entries (service only).

.PARAMETER NoStart
    Register the service but do not start it.

.PARAMETER NoDirectories
    Do not create/ACL the data directories.

.EXAMPLE
    .\scripts\create-backend-service.ps1
    .\scripts\create-backend-service.ps1 -InstallDir "C:\Program Files\WallpaperAI"
#>
param(
    [string]$InstallDir,
    [switch]$NoAutostart,
    [switch]$NoStart,
    [switch]$NoDirectories
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$ServiceName = 'WallpaperAIService'
$DisplayName = 'Wallpaper AI Background Service'

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $p = New-Object Security.Principal.WindowsPrincipal($id)
    return $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
if (-not (Test-Admin)) {
    throw 'This script must be run from an elevated (Administrator) PowerShell prompt.'
}

if (-not $InstallDir) {
    $pf = Join-Path $env:ProgramFiles 'WallpaperAI'
    if (Test-Path (Join-Path $pf 'WallpaperAIService.exe')) { $InstallDir = $pf }
    else { $InstallDir = Join-Path $Root 'target\release' }
}
$svcExe = Join-Path $InstallDir 'WallpaperAIService.exe'
$agentExe = Join-Path $InstallDir 'WallpaperAIUserAgent.exe'
$guiExe = Join-Path $InstallDir 'WallpaperAI.exe'
if (-not (Test-Path $svcExe)) { throw "WallpaperAIService.exe not found in $InstallDir" }

Write-Host "Backend binary: $svcExe"

# Remove a stale registration so binPath/recovery are refreshed. Stopping a
# service with an active worker can take a moment, so retry delete until the
# service is gone (0 = deleted, 1060 = not installed) and then retry create
# while a deleted service is still marked for deletion (1073).
& sc.exe stop $ServiceName 2>$null | Out-Null
for ($i = 0; $i -lt 30; $i++) {
    & sc.exe delete $ServiceName 2>$null | Out-Null
    $rc = $LASTEXITCODE
    if ($rc -eq 0 -or $rc -eq 1060) { break }
    Start-Sleep -Milliseconds 500
}
Start-Sleep -Milliseconds 300

# ---- 1. Windows service (the backend) ----
$binPath = '"' + $svcExe + '"'
$created = $false
for ($i = 0; $i -lt 20; $i++) {
    & sc.exe create $ServiceName binPath= $binPath start= delayed-auto DisplayName= $DisplayName obj= LocalSystem | Out-Null
    if ($LASTEXITCODE -eq 0) { $created = $true; break }
    Start-Sleep -Milliseconds 500
}
if (-not $created) { throw "sc.exe create failed after retries (the service may still be marked for deletion; close services.msc and retry)" }
& sc.exe description $ServiceName 'Local AI wallpaper generation background service: job queue, scheduler, inference worker.' | Out-Null
& sc.exe failure $ServiceName reset= 86400 actions= restart/5000/restart/15000/restart/60000 | Out-Null
& sc.exe failureflag $ServiceName 1 | Out-Null
& sc.exe config $ServiceName start= delayed-auto | Out-Null
Write-Host "Service '$ServiceName' registered (LocalSystem, delayed automatic start, restart on failure)."

# ---- 1b. Windows Event Log source (Application log) ----
# EventMessageFile points at the .NET Framework generic message table, whose
# message for every event id is simply the inserted string. This lets the
# service write arbitrary tracing lines with ReportEventW and have Event Viewer
# / Get-WinEvent display them as normal messages.
$eventKey = "HKLM:\SYSTEM\CurrentControlSet\Services\EventLog\Application\$ServiceName"
New-Item -Path $eventKey -Force | Out-Null
New-ItemProperty -Path $eventKey -Name 'EventMessageFile' -Value '%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\EventLogMessages.dll' -PropertyType ExpandString -Force | Out-Null
New-ItemProperty -Path $eventKey -Name 'TypesSupported' -Value 7 -PropertyType DWord -Force | Out-Null
Write-Host "Event Log source '$ServiceName' registered (Application log)."

# ---- 2. Data folders + permissions ----
if (-not $NoDirectories) {
    New-Item -ItemType Directory -Force -Path (Join-Path $env:ProgramData 'WallpaperAI\logs') | Out-Null
    $userData = Join-Path $env:LOCALAPPDATA 'WallpaperAI'
    foreach ($sub in @('', 'models', 'images', 'logs', 'tmp')) {
        New-Item -ItemType Directory -Force -Path (Join-Path $userData $sub) | Out-Null
    }
    # Users group may modify the machine-wide data/log directory (*S-1-5-32-545).
    # Per-user data stays private to the user (inherited profile ACL) and gets
    # an explicit full-control grant for the installing user.
    & icacls.exe (Join-Path $env:ProgramData 'WallpaperAI') /grant '*S-1-5-32-545:(OI)(CI)M' /T /C | Out-Null
    $me = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
    & icacls.exe $userData /grant "${me}:(OI)(CI)F" /T /C | Out-Null
    Write-Host 'Data directories created.'
}

# ---- 3. Client auto-start for every user ----
if (-not $NoAutostart) {
    if (-not (Test-Path $agentExe)) { throw "WallpaperAIUserAgent.exe not found in $InstallDir" }
    $runKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run'
    New-Item -Path $runKey -Force | Out-Null
    Set-ItemProperty -Path $runKey -Name 'WallpaperAIUserAgent' -Value ('"' + $agentExe + '"')
    Write-Host 'Auto-start registered (HKLM Run\WallpaperAIUserAgent): tray agent for every user.'
    if (Test-Path $guiExe) {
        Set-ItemProperty -Path $runKey -Name 'WallpaperAI' -Value ('"' + $guiExe + '" --autostart')
        Write-Host 'Auto-start registered (HKLM Run\WallpaperAI): hidden client window for every user.'
    } else {
        Write-Warning "WallpaperAI.exe not found in $InstallDir; GUI auto-start was not registered."
    }
    # Clean up the legacy per-user entry if an older build created one: the
    # machine-wide entry above already starts the agent for every user.
    $userRun = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    if (Test-Path $userRun) {
        Remove-ItemProperty -Path $userRun -Name 'WallpaperAIUserAgent' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path $userRun -Name 'WallpaperAI' -ErrorAction SilentlyContinue
    }
}

# ---- 4. Start ----
if (-not $NoStart) {
    & sc.exe start $ServiceName | Out-Null
    Start-Sleep -Seconds 2
    & sc.exe query $ServiceName
}

Write-Host 'Done.'
