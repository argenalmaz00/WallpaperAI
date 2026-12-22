#requires -Version 5.1
<#
.SYNOPSIS
    Uninstalls a script-installed Wallpaper AI: stops/removes the service,
    Event Log source and client autostart entries, removes shortcuts and the
    program folder. User data (models, images, history, settings) is kept.

.DESCRIPTION
    Run from an elevated PowerShell prompt. The Inno Setup uninstaller performs
    the same steps for copies installed with WallpaperAI-Setup.exe; this script
    complements scripts\install-app.ps1.

.PARAMETER InstallDir
    Program folder to remove. Defaults to %ProgramFiles%\WallpaperAI.

.PARAMETER KeepProcesses
    Do not terminate running WallpaperAI.exe / WallpaperAIUserAgent.exe.
#>
param(
    [string]$InstallDir = (Join-Path $env:ProgramFiles 'WallpaperAI'),
    [switch]$KeepProcesses
)

$ErrorActionPreference = 'Stop'

$uninstall = Join-Path $PSScriptRoot 'uninstall-service.ps1'
if (-not (Test-Path $uninstall)) { throw 'uninstall-service.ps1 not found next to uninstall-app.ps1' }
$params = @{}
if ($KeepProcesses) { $params['KeepProcesses'] = $true }
& $uninstall @params

$dstFull = [System.IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$programFiles = [System.IO.Path]::GetFullPath($env:ProgramFiles).TrimEnd('\')
# Safety: only delete a dedicated folder under Program Files (never a drive root
# or an unrelated directory).
if ($dstFull.StartsWith($programFiles + '\', [System.StringComparison]::OrdinalIgnoreCase) -and
    ($dstFull -ine $programFiles) -and (Test-Path $dstFull)) {
    $leaf = Split-Path -Leaf $dstFull
    if ($leaf -match '^WallpaperAI') {
        # Stopped service/terminated clients can hold executable file handles
        # for a short moment; retry until the folder is really gone.
        $removed = $false
        for ($i = 0; $i -lt 15; $i++) {
            if (-not (Test-Path $dstFull)) { $removed = $true; break }
            Remove-Item -Path $dstFull -Recurse -Force -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 400
        }
        if (Test-Path $dstFull) {
            throw "Could not remove '$dstFull' completely (some files are still locked). Close programs using it and run uninstall-app.ps1 again."
        }
        Write-Host "Removed program folder '$dstFull'."
    } else {
        Write-Warning "Refusing to remove '$dstFull' (folder name does not start with WallpaperAI)."
    }
}

$startDir = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Wallpaper AI'
if (Test-Path $startDir) {
    Remove-Item -Path $startDir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host 'Removed Start Menu shortcuts.'
}
$desk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Wallpaper AI.lnk'
if (Test-Path $desk) { Remove-Item -Path $desk -Force -ErrorAction SilentlyContinue }

Write-Host 'Shared data in %ProgramData%\WallpaperAI and generated images in Pictures\Wallpaper AI were kept.'
