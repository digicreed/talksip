<#
.SYNOPSIS
  Builds the Talk SIP Windows installer and its auto-update files.

.DESCRIPTION
  Produces a per-user NSIS installer (no administrator rights needed) and
  the file auto-update needs, in src-tauri\target\release\bundle\release:

    TalkSIP_<version>_x64-setup.exe   the installer
    latest.json                       tells installed copies about it

  Upload both to a GitHub release tagged v<version>. Installed copies look
  at the latest release, check the download against the update key and
  install it.

  The update key is read from %USERPROFILE%\.tauri\talksip-update.key (or
  the path in TALKSIP_UPDATE_KEY). Keep that file safe and private: without
  it no update can be published to existing installs, and with it anyone
  could publish one.

  The real SIP engine is linked only when PJSIP has been built first with
  scripts\build-pjsip.ps1; the script refuses to package the mock engine.

.PARAMETER Version
  New version (for example 0.2.0). Written to package.json, Cargo.toml and
  tauri.conf.json before building. Omit to build the current version.

.PARAMETER Notes
  Text shown to users with the update.

.PARAMETER Thumbprint
  Optional. Thumbprint of a code signing certificate in the current user's
  certificate store. When given, the app and the installer are signed.
  Without it the installer is unsigned and Windows shows an "unknown
  publisher" prompt on first run.
#>
param(
    [string]$Version,
    [string]$Notes = '',
    [string]$Thumbprint
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$pjsip = if ($env:PJSIP_DIR) { $env:PJSIP_DIR } else { Join-Path $root 'third_party\pjsip-install' }
if (-not (Test-Path (Join-Path $pjsip 'lib\pkgconfig\libpjproject.pc'))) {
    throw "PJSIP was not found at $pjsip. Run scripts\build-pjsip.ps1 first."
}

$key = if ($env:TALKSIP_UPDATE_KEY) { $env:TALKSIP_UPDATE_KEY } else { Join-Path $env:USERPROFILE '.tauri\talksip-update.key' }
if (-not (Test-Path $key)) { throw "The update signing key was not found at $key." }
$env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($key)
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = '' }

function Set-Text([string]$Path, [string]$Pattern, [string]$Replacement) {
    $text = [IO.File]::ReadAllText($Path)
    $regex = [regex]$Pattern
    if (-not $regex.IsMatch($text)) { throw "No version found in $Path" }
    [IO.File]::WriteAllText($Path, $regex.Replace($text, $Replacement, 1))
}

if ($Version) {
    if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Version must look like 1.2.3' }
    Set-Text (Join-Path $root 'package.json') '"version":\s*"[^"]+"' "`"version`": `"$Version`""
    Set-Text (Join-Path $root 'src-tauri\tauri.conf.json') '"version":\s*"[^"]+"' "`"version`": `"$Version`""
    Set-Text (Join-Path $root 'src-tauri\Cargo.toml') '(?m)^version = "[^"]+"' "version = `"$Version`""
    Write-Host "Version set to $Version"
}

if ($Thumbprint) {
    # Tauri signs the app and the installer itself when given a thumbprint.
    npm run tauri build -- --config "{`"bundle`":{`"windows`":{`"certificateThumbprint`":`"$Thumbprint`",`"digestAlgorithm`":`"sha256`",`"timestampUrl`":`"http://timestamp.digicert.com`"}}}"
} else {
    npm run tauri build
}
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }

$nsis = Join-Path $root 'src-tauri\target\release\bundle\nsis'
$built = Get-ChildItem $nsis -Filter '*-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $built) { throw 'The build finished but no installer was found' }
$signatureFile = "$($built.FullName).sig"
if (-not (Test-Path $signatureFile)) { throw 'The installer was built without an update signature' }

$current = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
$out = Join-Path $root 'src-tauri\target\release\bundle\release'
New-Item -ItemType Directory -Force $out | Out-Null
Get-ChildItem $out | Remove-Item -Force
# GitHub rewrites spaces in file names, so publish under a name without any.
$name = "TalkSIP_${current}_x64-setup.exe"
$installer = Copy-Item $built.FullName (Join-Path $out $name) -PassThru

$manifest = [ordered]@{
    version   = $current
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{
            signature = [IO.File]::ReadAllText($signatureFile).Trim()
            url       = "https://github.com/digicreed/talksip/releases/download/v$current/$name"
        }
    }
}
[IO.File]::WriteAllText((Join-Path $out 'latest.json'), ($manifest | ConvertTo-Json -Depth 5))

$hash = (Get-FileHash $installer.FullName -Algorithm SHA256).Hash.ToLower()
$signature = (Get-AuthenticodeSignature $installer.FullName).Status
Write-Host ''
Write-Host "Release files: $out"
Write-Host "Installer:     $name"
Write-Host ("Size:          {0:N1} MB" -f ($installer.Length / 1MB))
Write-Host "SHA-256:       $hash"
Write-Host "Code signing:  $signature"
