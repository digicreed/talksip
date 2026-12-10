<#
.SYNOPSIS
  Adds the Linux and macOS packages to a release, so that one latest.json
  serves auto-update on every system.

.DESCRIPTION
  The Linux and macOS packages are built on GitHub (the "Linux and macOS
  build" workflow), which never sees the update signing key. This script
  signs the downloaded packages here, with the key on this PC, and adds
  them to the latest.json that release.ps1 wrote for Windows.

  Run release.ps1 first, then download and unzip the workflow's artifacts
  (linux-packages, macos-aarch64, macos-x64) into one folder and pass it as
  -Dir. Afterwards upload everything in
  src-tauri\target\release\bundle\release to the GitHub release.

  A system whose package is missing is left out of latest.json: installed
  copies there are simply not offered this update.

.PARAMETER Dir
  Folder holding the downloaded packages. Subfolders are searched too.
#>
param(
    [Parameter(Mandatory)][string]$Dir
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$out = Join-Path $root 'src-tauri\target\release\bundle\release'
$manifestFile = Join-Path $out 'latest.json'
if (-not (Test-Path $manifestFile)) { throw "No latest.json in $out. Run scripts\release.ps1 first." }
$manifest = Get-Content $manifestFile -Raw | ConvertFrom-Json
$version = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
if ($manifest.version -ne $version) { throw "latest.json is for $($manifest.version) but the project is at $version. Run scripts\release.ps1 again." }

$key = if ($env:TALKSIP_UPDATE_KEY) { $env:TALKSIP_UPDATE_KEY } else { Join-Path $env:USERPROFILE '.tauri\talksip-update.key' }
if (-not (Test-Path $key)) { throw "The update signing key was not found at $key." }
$password = if ($env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD } else { '' }

# File name ending -> the names the updater looks under, most specific
# first. Each system asks for "<system>-<processor>-<package kind>" and
# then "<system>-<processor>"; an AppImage is the fallback on Linux.
$kinds = [ordered]@{
    '_amd64.AppImage'     = @('linux-x86_64-appimage', 'linux-x86_64')
    '_amd64.deb'          = @('linux-x86_64-deb')
    '_aarch64.app.tar.gz' = @('darwin-aarch64')
    '_x64.app.tar.gz'     = @('darwin-x86_64')
}
# Published for people to download, but not used by the updater.
$extras = @('_aarch64.dmg', '_x64.dmg')

$found = Get-ChildItem $Dir -Recurse -File
$added = @()
foreach ($ending in $kinds.Keys) {
    $name = "TalkSIP_$version$ending"
    $file = $found | Where-Object Name -eq $name | Select-Object -First 1
    if (-not $file) {
        $other = $found | Where-Object { $_.Name -like "TalkSIP_*$ending" } | Select-Object -First 1
        if ($other) { throw "$($other.Name) is not version $version. Download the packages built from the v$version tag." }
        Write-Warning "$name was not found; $($kinds[$ending][-1]) gets no update from this release."
        continue
    }
    $target = Copy-Item $file.FullName (Join-Path $out $name) -PassThru -Force
    # The version goes into the signature, so a tampered latest.json cannot
    # pass an old package off as a new one.
    $signArgs = @('run', 'tauri', 'signer', 'sign', '--', '--private-key-path', $key, '--app-version', $version)
    if ($password) { $signArgs += @('--password', $password) } else { $signArgs += '--password=' }
    $signArgs += $target.FullName
    npm @signArgs | Out-Null
    $signatureFile = "$($target.FullName).sig"
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $signatureFile)) { throw "Signing $name failed" }
    $entry = [ordered]@{
        signature = [IO.File]::ReadAllText($signatureFile).Trim()
        url       = "https://github.com/digicreed/talksip/releases/download/v$version/$name"
    }
    Remove-Item $signatureFile
    foreach ($platform in $kinds[$ending]) {
        $manifest.platforms | Add-Member -NotePropertyName $platform -NotePropertyValue $entry -Force
    }
    $added += $name
}
foreach ($ending in $extras) {
    $name = "TalkSIP_$version$ending"
    $file = $found | Where-Object Name -eq $name | Select-Object -First 1
    if ($file) { Copy-Item $file.FullName (Join-Path $out $name) -Force; $added += $name }
}
if (-not $added) { throw "No Talk SIP $version packages were found in $Dir" }

[IO.File]::WriteAllText($manifestFile, ($manifest | ConvertTo-Json -Depth 5))

Write-Host ''
Write-Host "Release files: $out"
Write-Host "Added:         $($added -join ', ')"
Write-Host "Auto-update:   $(($manifest.platforms.PSObject.Properties.Name) -join ', ')"
Write-Host 'Upload every file in that folder to the GitHub release.'
