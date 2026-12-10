# Talk SIP

A lightweight, open-source SIP softphone for the desktop, by Talkloop.

> **Status: Phases 7 and 8 in progress.** Talk SIP registers with a SIP
> server and makes and receives audio calls through PJSIP over UDP, TCP or
> TLS, with optional SRTP. Calling: hold, mute, DTMF, DND, auto answer, call
> waiting, blind and attended transfer, three-way conference and recording
> (WAV). Codecs: Opus, G.722, G.711, GSM, iLBC and Speex, in an order you
> choose. Also: text messaging (SIP MESSAGE) with a chat view, voicemail
> indicator, custom ringtone, saved account (password in the system's
> credential store), call log, contacts, audio device and level settings including
> WASAPI devices, STUN, ICE, optional TLS certificate verification, system
> tray and start with Windows, contact presence, click-to-call for `tel:`
> and `sip:` links, import/export of settings and contacts, and up to four
> accounts at once. It keeps running in the tray when its window is closed
> and comes to the front when a call arrives. Not there yet: an installer,
> video, and the rest of the checklist below.

## Platforms

| System | Packages | Status |
| --- | --- | --- |
| Windows 10/11 (x64) | Installer (`-setup.exe`), Microsoft Store | Released; used daily |
| Linux (x86_64) | `.deb`, AppImage | **New, untested with real calls** |
| macOS 11+ (Apple silicon and Intel) | `.dmg` | **Beta** |

The Linux and macOS versions are built from the same code and are checked
automatically on GitHub: they compile, the tests pass (including a call the
program places to itself, without sound devices), and each package is
started once and a screenshot taken. Nobody has yet used them on a real
computer. Not verified on Linux or macOS: real calls and sound, microphone
permission, the tray icon, opening `tel:`/`sip:` links, start at sign-in,
the password store, and auto-update. The macOS version stays labelled beta
until someone with a Mac confirms a real call works; reports are welcome.

Differences between the systems:

- **Sound:** WMME and WASAPI on Windows, CoreAudio on macOS, ALSA on Linux
  (which today's desktops route to PipeWire or PulseAudio).
- **TLS:** the system's own library and trusted certificates everywhere:
  Schannel on Windows, Apple's Network framework on macOS, GnuTLS on Linux.
  OpenSSL is not linked on any of them.
- **Passwords:** Windows Credential Manager, the macOS Keychain, or the
  Secret Service on Linux (GNOME Keyring, KWallet); never a file.
- **Phone links:** the registry on Windows, the app's `Info.plist` on macOS,
  the `.desktop` entry and `mimeapps.list` on Linux.
- **Linux tray:** GNOME shows tray icons only with the AppIndicator
  extension. Without one, start Talk SIP again to bring its window back.
- **macOS first start:** until the app is signed with an Apple certificate
  (see [docs/MACOS_SIGNING.md](docs/MACOS_SIGNING.md)), macOS blocks it
  once; allow it under System Settings → Privacy & Security → Open Anyway.

## Installer and updates

`scripts\release.ps1 -Version 1.2.3 -Notes "What changed"` builds a per-user
Windows installer (no administrator rights needed) and a `latest.json`
into `src-tauri\target\release\bundle\release`, and prints the installer's
SHA-256. Build PJSIP first with `scripts\build-pjsip.ps1`.

Publishing both files as a GitHub release tagged `v1.2.3` is what ships an
update: installed copies check the latest release at startup, verify the
download against the update key and offer to install it. The private half
of that key lives outside the repository, in
`%USERPROFILE%\.tauri\talksip-update.key`. Back it up; updates cannot be
published to existing installs without it.

The Linux and macOS packages are built on GitHub by the
[Linux and macOS build](.github/workflows/desktop.yml) workflow, then signed
for auto-update on the same PC with `scripts\add-platforms.ps1`, which adds
them to that `latest.json`. The whole procedure is in
[docs/RELEASING.md](docs/RELEASING.md).

The installer is not signed with a purchased certificate, so Windows shows
an "unknown publisher" prompt the first time it runs; choose "More info",
then "Run anyway". Passing `-Thumbprint` signs it with a certificate from
your certificate store.

The [Release build](.github/workflows/release.yml) workflow builds the same
installer on GitHub's machines, for version tags and on request.

## Code signing policy

Talk SIP has applied for free code signing from SignPath Foundation; until
that is granted, releases are not code signed. Who can approve a release,
what gets signed and what the app sends over the network are set out in the
[code signing policy](docs/CODE_SIGNING_POLICY.md).

## Stack

- **Shell:** [Tauri 2](https://tauri.app) (Rust + the system web view:
  WebView2, WKWebView or WebKitGTK)
- **UI:** SvelteKit (static SPA) + TypeScript, in `src/`
- **Core:** Rust, in `src-tauri/src/`
  - `sip/mod.rs`: the `SipEngine` trait and event types every engine implements
  - `sip/pjsip.rs`: the real engine, over the C shim in `src-tauri/shim/`
  - `sip/mock.rs`: in-memory engine used when PJSIP has not been built
  - `commands.rs`: Tauri commands called by the UI (`src/lib/sip.ts`)
  - `storage.rs`: settings and the saved account; the password goes to the OS
    credential store, never to disk
- **SIP stack:** [PJSIP](https://www.pjsip.org) 2.18, built from source into
  `third_party/` (not committed)

## Build from source

Every system needs Node.js 20+, Rust (stable, from https://rustup.rs),
CMake and git. PJSIP is built once into `third_party/` (about 5 minutes);
without it the build prints a warning and uses the mock engine.

### Windows

- Visual Studio Build Tools with the "Desktop development with C++" workload
- WebView2 runtime (preinstalled on Windows 11)

```sh
npm install
./scripts/build-pjsip.ps1   # once
npm run tauri dev           # run the desktop app
npm run tauri build         # build the NSIS installer
```

### Linux (Debian, Ubuntu 22.04 or newer)

```sh
sudo apt install build-essential cmake pkg-config file \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev \
  libasound2-dev libgnutls28-dev uuid-dev libdbus-1-dev
npm install
./scripts/build-pjsip.sh    # once
npm run tauri dev           # run the desktop app
npm run tauri build         # build the .deb and the AppImage
```

The packages land in `src-tauri/target/release/bundle/`. Building them
locally with the project's `tauri.conf.json` expects the update signing key;
without it add `-- --config '{"bundle":{"createUpdaterArtifacts":false}}'`.

### macOS (beta)

- Xcode command line tools (`xcode-select --install`)

```sh
npm install
./scripts/build-pjsip.sh    # once
npm run tauri dev           # run the desktop app
npm run tauri build -- --config '{"bundle":{"createUpdaterArtifacts":false,"macOS":{"signingIdentity":"-"}}}'
```

That builds `Talk SIP.app` and a `.dmg` for the Mac's own processor, with an
ad-hoc signature. macOS asks for microphone access at the first call.

### Checks

`npm run check` type-checks the UI. Rust checks run from `src-tauri/`:
`cargo test` and `cargo clippy`. With PJSIP built, `cargo test` registers
against a local fake registrar and places a real loopback call. To include
TLS, run `python scripts/fake-tls-registrar.py 5061` and set
`TALKSIP_TEST_TLS_PORT=5061`.

## Roadmap

1. ~~Core calling: PJSIP engine behind `SipEngine`~~ (done; interop testing against real PBXs still open)
2. ~~Audio devices and volume, ring tones, tray, saved account~~ (done)
3. ~~Persistent call log and contacts~~ (done; stored as JSON files)
4. ~~Hold, transfer, conference, recording, DND, auto-answer~~ (done)
5. ~~TLS verification, SRTP, STUN/ICE, codec selection~~ (done; interop testing against real PBXs still open)
6. ~~Windows installer (unsigned) and auto-update~~ (done)
7. Audio quality and parity: ~~Opus, WASAPI devices, call waiting, custom
   ringtone, voicemail indicator, presence, import/export, separate ring
   device, shortcut buttons~~ (done)
8. Beyond audio: ~~text messaging, click-to-call (`tel:`/`sip:` links),
   multiple accounts~~ (done); video
9. Linux and macOS: builds, packages and automatic checks (done); testing
   with real calls on real machines (open)

## MicroSIP parity checklist

Features of MicroSIP 3.22 that Talk SIP aims to match. So far only basic
calling, hold, DTMF, DND and auto answer work against a real SIP stack.

**Main window**
- Phone, Logs and Contacts tabs; contacts list with name, number and search
- Dial box with history dropdown; keypad with redial, backspace, `+` and clear
- Call, video call and message buttons; speaker and microphone volume sliders
- DND, AA (auto answer), CONF and REC toggles; account status bar
- Separate call/chat window with per-call tabs, Last Call and Close All

**Menu**
- Add Account, Settings (Ctrl+P), Shortcuts (Ctrl+S), Always on Top
- Export/Import of configuration, call log and contacts
- Visit Website (Ctrl+W), Help with version, Exit (Ctrl+Q)

**Account**
- Account name, SIP server, SIP proxy, username, domain, login, password, display name
- Voicemail number, dialing prefix, dial plan, hide caller ID
- Media encryption, transport (UDP/TCP/TLS), public address
- Register refresh, keep-alive, publish presence, allow IP rewrite, ICE, disable session timers

**Settings**
- Single call mode, call waiting, bring to front on incoming call
- Ringtone and volume; ring device, speaker and microphone selection
- Microphone amplification, software level adjustment
- Codec selection and ordering (Opus, G.722, G.722.1, G.723, G.729, GSM, G.711 A-law/u-law)
- VAD, echo cancellation, Opus stereo, force codec for incoming
- Video: disable video, camera, video codec (H.264, H.263, VP8, VP9), bitrate
- Network: source port, rport, RTP port range, nameserver, DNS SRV, STUN server
- Call recording folder and format (MP3/WAV)
- DTMF method, auto answer mode, call forwarding with delay, feature codes
- Deny incoming, directory of users, default list action
- Media buttons, headset support, sound events, log file, local account
- Random popup position, multi-monitor support, disable messaging, handle IP changes
- Check for updates, run at system startup, crash reports

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
