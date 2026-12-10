#!/usr/bin/env bash
# Fetches and builds the pinned Opus and PJSIP releases into third_party/,
# on Linux and macOS. The Windows counterpart is build-pjsip.ps1; versions
# and options are kept the same.
#
# Linux needs git, CMake, a C/C++ compiler and the ALSA, GnuTLS and uuid
# headers (Debian/Ubuntu: libasound2-dev libgnutls28-dev uuid-dev).
# macOS needs git, CMake and the Xcode command line tools.
set -euo pipefail

PJSIP_VERSION=2.18
OPUS_VERSION=v1.5.2
# The oldest macOS the app runs on; also the oldest that runs on Apple silicon.
MACOS_MINIMUM=11.0

root="$(cd "$(dirname "$0")/.." && pwd)/third_party"
src="$root/pjproject"
build="$root/pjsip-build"
install="$root/pjsip-install"
opus_src="$root/opus"
opus_build="$root/opus-build"
opus_install="$root/opus-install"

# Static libraries that can go into a shared library or a position
# independent program, installed under lib/ on every distribution.
common=(
    -DCMAKE_BUILD_TYPE=Release
    -DCMAKE_POSITION_INDEPENDENT_CODE=ON
    -DBUILD_SHARED_LIBS=OFF
    -DCMAKE_INSTALL_LIBDIR=lib
)

case "$(uname -s)" in
Linux)
    # Sound goes through ALSA, which on today's desktops is itself routed
    # to PulseAudio or PipeWire. TLS uses GnuTLS with the system's trusted
    # certificates, the counterpart of Schannel on Windows.
    platform=(-DPJLIB_WITH_SSL=gnutls -DPJMEDIA_WITH_AUDIODEV_ALSA=ON)
    expect=(-lasound -lgnutls)
    ;;
Darwin)
    # Sound uses CoreAudio. TLS uses Apple's Network framework with the
    # system keychain's trusted certificates.
    common+=("-DCMAKE_OSX_DEPLOYMENT_TARGET=$MACOS_MINIMUM")
    platform=(-DPJLIB_WITH_SSL=apple -DPJMEDIA_WITH_AUDIODEV_COREAUDIO=ON)
    expect=(CoreAudio Network)
    ;;
*)
    echo "Unsupported system: $(uname -s). On Windows use scripts/build-pjsip.ps1." >&2
    exit 1
    ;;
esac

mkdir -p "$root"
if [ ! -d "$src" ]; then
    git -c advice.detachedHead=false clone --depth 1 --branch "$PJSIP_VERSION" \
        https://github.com/pjsip/pjproject.git "$src"
fi

# Opus is built first as a static library for PJSIP to link.
if [ ! -d "$opus_src" ]; then
    git -c advice.detachedHead=false clone --depth 1 --branch "$OPUS_VERSION" \
        https://github.com/xiph/opus.git "$opus_src"
fi
cmake -S "$opus_src" -B "$opus_build" "${common[@]}" \
    -DOPUS_BUILD_SHARED_LIBRARY=OFF -DOPUS_BUILD_TESTING=OFF -DOPUS_BUILD_PROGRAMS=OFF \
    "-DCMAKE_INSTALL_PREFIX=$opus_install"
cmake --build "$opus_build" --parallel
cmake --install "$opus_build"

# Audio only. Codecs: Opus, G.711, G.722, GSM, iLBC and Speex. The C++
# backends add WebRTC echo cancellation. SRTP uses its own ciphers, so
# OpenSSL is never linked, even on a machine that has it installed. The
# optional libraries PJSIP would pick up when it finds them installed (UPnP
# and the AMR, SILK and G.729 codecs) are turned off, so the result does not
# depend on what the build machine happens to have.
cmake -S "$src" -B "$build" "${common[@]}" \
    -DPJ_WITH_CXX=ON -DPJ_BUILD_APPS=OFF -DPJMEDIA_WITH_VIDEO=OFF -DBUILD_TESTING=OFF \
    -DSRTP_WITH_OPENSSL=OFF -DPJMEDIA_WITH_OPUS_CODEC=ON "${platform[@]}" \
    -DPJNATH_WITH_UPNP=OFF -DPJMEDIA_WITH_OPENCORE_AMRNB_CODEC=OFF \
    -DPJMEDIA_WITH_OPENCORE_AMRWB_CODEC=OFF -DPJMEDIA_WITH_SILK_CODEC=OFF \
    -DPJMEDIA_WITH_BCG729_CODEC=OFF \
    "-DCMAKE_PREFIX_PATH=$opus_install" "-DOPUS_INCLUDE_DIR=$opus_install/include" \
    "-DOPUS_LIBRARY=$opus_install/lib/libopus.a" \
    "-DCMAKE_INSTALL_PREFIX=$install"
cmake --build "$build" --parallel
cmake --install "$build"

# PJSIP leaves out a part whose library it cannot find and carries on. A
# phone without sound, TLS or Opus must not be built by accident.
pc="$install/lib/pkgconfig/libpjproject.pc"
for needed in "${expect[@]}" opus; do
    if ! grep -q -- "$needed" "$pc"; then
        echo "PJSIP was built without '$needed' (see $pc); a development package is probably missing." >&2
        exit 1
    fi
done
if grep -qE -- '-l(ssl|crypto)( |$)' "$pc"; then
    echo "PJSIP picked up OpenSSL (see $pc); this build must not link it." >&2
    exit 1
fi

echo "PJSIP $PJSIP_VERSION installed to $install"
