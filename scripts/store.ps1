<#
.SYNOPSIS
  Builds the Microsoft Store package (MSIX) of Talk SIP.

.DESCRIPTION
  Packages the same talksip.exe the installer ships, with the manifest in
  src-tauri\store, into src-tauri\target\release\bundle\store. The package
  is left unsigned: the Microsoft Store signs it when it is submitted.

  The three identity values are shown in Partner Center under Product
  management, Product identity, once the app name has been reserved. With
  none given, a placeholder identity is used so the package can be built
  and checked before the Store account exists; such a package cannot be
  submitted.

.PARAMETER IdentityName
  Package/Identity/Name, for example 12345Talkloop.TalkSIP.

.PARAMETER Publisher
  Package/Identity/Publisher, for example CN=01234567-89AB-CDEF-0123-456789ABCDEF.

.PARAMETER PublisherDisplayName
  Package/Properties/PublisherDisplayName, for example Talkloop.

.PARAMETER SkipBuild
  Package the talksip.exe that is already built instead of building again.
#>
param(
    [string]$IdentityName = 'Talkloop.TalkSIP',
    [string]$Publisher = 'CN=Talkloop',
    [string]$PublisherDisplayName = 'Talkloop',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx) { throw 'makeappx.exe was not found. Install the Windows SDK.' }

if (-not $SkipBuild) {
    $pjsip = if ($env:PJSIP_DIR) { $env:PJSIP_DIR } else { Join-Path $root 'third_party\pjsip-install' }
    if (-not (Test-Path (Join-Path $pjsip 'lib\pkgconfig\libpjproject.pc'))) {
        throw "PJSIP was not found at $pjsip. Run scripts\build-pjsip.ps1 first."
    }
    # Only the program is needed; the Store package replaces the installer.
    npm run tauri build -- --no-bundle
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
}

$exe = Join-Path $root 'src-tauri\target\release\talksip.exe'
if (-not (Test-Path $exe)) { throw "The program was not found at $exe" }
$version = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
if ((Get-Item $exe).VersionInfo.ProductVersion -ne $version) {
    throw "talksip.exe is version $((Get-Item $exe).VersionInfo.ProductVersion) but package.json says $version. Build again."
}

$out = Join-Path $root 'src-tauri\target\release\bundle\store'
$layout = Join-Path $out 'layout'
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $layout 'Assets') | Out-Null

Copy-Item $exe $layout
foreach ($logo in 'StoreLogo.png', 'Square44x44Logo.png', 'Square150x150Logo.png') {
    Copy-Item (Join-Path $root "src-tauri\icons\$logo") (Join-Path $layout 'Assets')
}

# The Store requires a four-part version ending in 0.
$escape = { param($text) [Security.SecurityElement]::Escape($text) }
$manifest = [IO.File]::ReadAllText((Join-Path $root 'src-tauri\store\AppxManifest.xml'))
$manifest = $manifest.Replace('{{IdentityName}}', (& $escape $IdentityName)).
    Replace('{{Publisher}}', (& $escape $Publisher)).
    Replace('{{PublisherDisplayName}}', (& $escape $PublisherDisplayName)).
    Replace('{{Version}}', "$version.0")
[IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'), $manifest)

$package = Join-Path $out "TalkSIP_${version}_x64.msix"
& $makeappx.FullName pack /d $layout /p $package /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Packaging failed' }

Write-Host ''
Write-Host "Store package: $package"
Write-Host ("Size:          {0:N1} MB" -f ((Get-Item $package).Length / 1MB))
Write-Host "Identity:      $IdentityName, $Publisher"
if ($Publisher -eq 'CN=Talkloop') {
    Write-Host 'Placeholder identity: pass the values from Partner Center before submitting.'
}
