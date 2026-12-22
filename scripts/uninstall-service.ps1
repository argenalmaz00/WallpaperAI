#requires -Version 5.1
<#
.SYNOPSIS
    Stops the Wallpaper AI service, deletes its registration and removes the
    per-user agent auto-start entry. User data (models, images, settings) is kept.

.DESCRIPTION
    Run from an elevated PowerShell prompt. The installer's own uninstaller
    performs the same steps; this script is for development builds and for
    manual cleanup.

.PARAMETER KeepAgentEntry
    Do not remove the HKLM Run entry for WallpaperAIUserAgent.

.PARAMETER KeepProcesses
    Do not terminate running WallpaperAIUserAgent.exe / WallpaperAI.exe processes.
#>
param(
    [switch]$KeepAgentEntry,
    [switch]$KeepProcesses
)

$ErrorActionPreference = 'Stop'
$ServiceName = 'WallpaperAIService'

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $p = New-Object Security.Principal.WindowsPrincipal($id)
    return $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
if (-not (Test-Admin)) { throw 'This script must be run from an elevated (Administrator) PowerShell prompt.' }

& sc.exe stop $ServiceName 2>$null | Out-Null
for ($i = 0; $i -lt 30; $i++) {
    & sc.exe delete $ServiceName 2>$null | Out-Null
    $rc = $LASTEXITCODE
    if ($rc -eq 0 -or $rc -eq 1060) { break }
    Start-Sleep -Milliseconds 500
}
Write-Host "Service '$ServiceName' removed (or was not installed)."

$eventKey = "HKLM:\SYSTEM\CurrentControlSet\Services\EventLog\Application\$ServiceName"
if (Test-Path $eventKey) {
    Remove-Item -Path $eventKey -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "Event Log source '$ServiceName' removed."
}

if (-not $KeepProcesses) {
    foreach ($name in @('WallpaperAIUserAgent.exe', 'WallpaperAI.exe')) {
        $procName = $name -replace '\.exe$', ''
        Get-Process -Name $procName -ErrorAction SilentlyContinue | ForEach-Object {
            try { $_.Kill() } catch { }
        }
        # Wait until the process is gone so its executable files are unlocked
        # before callers remove or replace the install folder.
        for ($i = 0; $i -lt 25; $i++) {
            if (-not (Get-Process -Name $procName -ErrorAction SilentlyContinue)) { break }
            Start-Sleep -Milliseconds 200
        }
    }
}

if (-not $KeepAgentEntry) {
    $runKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run'
    if (Test-Path $runKey) {
        Remove-ItemProperty -Path $runKey -Name 'WallpaperAIUserAgent' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path $runKey -Name 'WallpaperAI' -ErrorAction SilentlyContinue
    }
    Write-Host 'Removed HKLM Run entries (WallpaperAIUserAgent, WallpaperAI).'
}
Write-Host 'Shared data in %ProgramData%\WallpaperAI and generated images in Pictures\Wallpaper AI were kept.'
