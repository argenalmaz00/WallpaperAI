#requires -Version 5.1
<#
.SYNOPSIS
    Registers and starts the Wallpaper AI background service (WallpaperAIService)
    and the auto-start entries for the desktop clients.

.DESCRIPTION
    Thin wrapper around scripts\create-backend-service.ps1 (kept for
    compatibility with earlier documentation and automation).

    See create-backend-service.ps1 for details: Windows service with delayed
    automatic start and failure recovery, HKLM Run entries for
    WallpaperAIUserAgent.exe and WallpaperAI.exe --autostart (start for every
    interactive user, including new accounts), data folders and ACLs.

.PARAMETER InstallDir
    Directory containing WallpaperAIService.exe (and the other binaries).

.PARAMETER NoAgentStartup
    Do not add the HKLM Run auto-start entries (service only).

.PARAMETER NoStart
    Register the service but do not start it.

.EXAMPLE
    .\scripts\install-service.ps1
    .\scripts\install-service.ps1 -InstallDir "C:\Program Files\WallpaperAI"
#>
param(
    [string]$InstallDir,
    [switch]$NoAgentStartup,
    [switch]$NoStart
)

$ErrorActionPreference = 'Stop'
$creator = Join-Path $PSScriptRoot 'create-backend-service.ps1'
if (-not (Test-Path $creator)) { throw "create-backend-service.ps1 not found next to install-service.ps1" }
$forward = @{}
if ($PSBoundParameters.ContainsKey('InstallDir')) { $forward['InstallDir'] = $InstallDir }
if ($NoAgentStartup) { $forward['NoAutostart'] = $true }
if ($NoStart) { $forward['NoStart'] = $true }
& $creator @forward
if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
