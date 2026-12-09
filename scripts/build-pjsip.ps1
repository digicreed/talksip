# Fetches and builds the pinned Opus and PJSIP releases into third_party/.
# Requires git, CMake and the Visual Studio 2022 C++ Build Tools.
$ErrorActionPreference = 'Stop'
$PjsipVersion = '2.18'
$OpusVersion = 'v1.5.2'

$root = Join-Path (Split-Path $PSScriptRoot -Parent) 'third_party'
$src = Join-Path $root 'pjproject'
$build = Join-Path $root 'pjsip-build'
$install = Join-Path $root 'pjsip-install'

New-Item -ItemType Directory -Force $root | Out-Null
if (-not (Test-Path $src)) {
    git -c advice.detachedHead=false clone --depth 1 --branch $PjsipVersion https://github.com/pjsip/pjproject.git $src
    if ($LASTEXITCODE) { throw 'git clone failed' }
}

# Opus is built first as a static library for PJSIP to link.
$opusSrc = Join-Path $root 'opus'
$opusBuild = Join-Path $root 'opus-build'
$opusInstall = Join-Path $root 'opus-install'
if (-not (Test-Path $opusSrc)) {
    git -c advice.detachedHead=false clone --depth 1 --branch $OpusVersion https://github.com/xiph/opus.git $opusSrc
    if ($LASTEXITCODE) { throw 'git clone of opus failed' }
}
cmake -S $opusSrc -B $opusBuild -G 'Visual Studio 17 2022' -A x64 `
    -DOPUS_BUILD_SHARED_LIBRARY=OFF -DOPUS_BUILD_TESTING=OFF -DOPUS_BUILD_PROGRAMS=OFF `
    "-DCMAKE_INSTALL_PREFIX=$opusInstall"
if ($LASTEXITCODE) { throw 'opus configure failed' }
cmake --build $opusBuild --config Release --parallel
if ($LASTEXITCODE) { throw 'opus build failed' }
cmake --install $opusBuild --config Release
if ($LASTEXITCODE) { throw 'opus install failed' }

# Audio only. Codecs: Opus, G.711, G.722, GSM, iLBC and Speex. The C++
# backends add WASAPI audio devices and WebRTC echo cancellation. TLS uses
# Windows Schannel and SRTP its own ciphers, so OpenSSL is never linked,
# even on a machine that has it installed.
cmake -S $src -B $build -G 'Visual Studio 17 2022' -A x64 `
    -DPJ_WITH_CXX=ON -DPJ_BUILD_APPS=OFF -DPJMEDIA_WITH_VIDEO=OFF -DBUILD_TESTING=OFF -DPJLIB_WITH_SSL=schannel -DSRTP_WITH_OPENSSL=OFF `
    -DPJMEDIA_WITH_OPUS_CODEC=ON -DPJMEDIA_WITH_AUDIODEV_WASAPI=ON `
    "-DCMAKE_PREFIX_PATH=$opusInstall" "-DOPUS_INCLUDE_DIR=$opusInstall\include" "-DOPUS_LIBRARY=$opusInstall\lib\opus.lib" `
    "-DCMAKE_INSTALL_PREFIX=$install"
if ($LASTEXITCODE) { throw 'cmake configure failed' }
cmake --build $build --config Release --parallel
if ($LASTEXITCODE) { throw 'cmake build failed' }
cmake --install $build --config Release
if ($LASTEXITCODE) { throw 'cmake install failed' }

Write-Host "PJSIP $PjsipVersion installed to $install"
