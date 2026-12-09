<#
.SYNOPSIS
  Builds the Talk SIP Windows installer.

.DESCRIPTION
  Produces a per-user NSIS installer (no administrator rights needed) under
  src-tauri\target\release\bundle\nsis and prints its SHA-256.

  The real SIP engine is linked only when PJSIP has been built first with
  scripts\build-pjsip.ps1; the script refuses to package the mock engine.

.PARAMETER Version
  New version (for example 0.2.0). Written to package.json, Cargo.toml and
  tauri.conf.json before building. Omit to build the current version.

.PARAMETER Thumbprint
  Optional. Thumbprint of a code signing certificate in the current user's
  certificate store. When given, the app and the installer are signed.
  Without it the installer is unsigned and Windows shows an "unknown
  publisher" prompt on first run.
#>
param(
    [string]$Version,
    [string]$Thumbprint
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$pjsip = if ($env:PJSIP_DIR) { $env:PJSIP_DIR } else { Join-Path $root 'third_party\pjsip-install' }
if (-not (Test-Path (Join-Path $pjsip 'lib\pkgconfig\libpjproject.pc'))) {
    throw "PJSIP was not found at $pjsip. Run scripts\build-pjsip.ps1 first."
}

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

$installer = Get-ChildItem (Join-Path $root 'src-tauri\target\release\bundle\nsis') -Filter '*-setup.exe' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $installer) { throw 'The build finished but no installer was found' }

$hash = (Get-FileHash $installer.FullName -Algorithm SHA256).Hash.ToLower()
$signature = (Get-AuthenticodeSignature $installer.FullName).Status
Write-Host ''
Write-Host "Installer: $($installer.FullName)"
Write-Host ("Size:      {0:N1} MB" -f ($installer.Length / 1MB))
Write-Host "SHA-256:   $hash"
Write-Host "Signature: $signature"
