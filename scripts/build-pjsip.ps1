# Fetches and builds the pinned PJSIP release into third_party/pjsip-install.
# Requires git, CMake and the Visual Studio 2022 C++ Build Tools.
$ErrorActionPreference = 'Stop'
$PjsipVersion = '2.18'

$root = Join-Path (Split-Path $PSScriptRoot -Parent) 'third_party'
$src = Join-Path $root 'pjproject'
$build = Join-Path $root 'pjsip-build'
$install = Join-Path $root 'pjsip-install'

New-Item -ItemType Directory -Force $root | Out-Null
if (-not (Test-Path $src)) {
    git -c advice.detachedHead=false clone --depth 1 --branch $PjsipVersion https://github.com/pjsip/pjproject.git $src
    if ($LASTEXITCODE) { throw 'git clone failed' }
}

# C only, no video: audio calls with G.711, G.722, GSM, iLBC and Speex.
# TLS uses Windows Schannel, so there is no OpenSSL dependency.
cmake -S $src -B $build -G 'Visual Studio 17 2022' -A x64 `
    -DPJ_WITH_CXX=OFF -DPJ_BUILD_APPS=OFF -DPJMEDIA_WITH_VIDEO=OFF -DBUILD_TESTING=OFF -DPJLIB_WITH_SSL=schannel `
    "-DCMAKE_INSTALL_PREFIX=$install"
if ($LASTEXITCODE) { throw 'cmake configure failed' }
cmake --build $build --config Release --parallel
if ($LASTEXITCODE) { throw 'cmake build failed' }
cmake --install $build --config Release
if ($LASTEXITCODE) { throw 'cmake install failed' }

Write-Host "PJSIP $PjsipVersion installed to $install"
