# Releasing Talk SIP

One release serves Windows, Linux and macOS, and one `latest.json` tells
installed copies on all of them that an update exists.

The update signing key (`%USERPROFILE%\.tauri\talksip-update.key`) stays on
the maintainer's PC. It is never uploaded to GitHub and never committed.
GitHub builds the Linux and macOS packages; this PC signs them.

## Steps

1. **Build Windows and set the version** (on the Windows PC):

   ```powershell
   scripts\release.ps1 -Version 1.2.3 -Notes "What changed"
   ```

   This writes the installer and a `latest.json` that lists Windows only
   into `src-tauri\target\release\bundle\release`.

2. **Commit the version change, tag it and push the tag** (`v1.2.3`). The
   tag starts two workflows on GitHub: *Release build* (Windows installer)
   and *Linux and macOS build*.

3. **Download the Linux and macOS packages.** When *Linux and macOS build*
   has finished, open its run page and download the artifacts
   `linux-packages`, `macos-aarch64` and `macos-x64`. Unzip them into one
   folder, for example `Downloads\talksip-1.2.3`.

4. **Sign them and add them to `latest.json`:**

   ```powershell
   scripts\add-platforms.ps1 -Dir "$HOME\Downloads\talksip-1.2.3"
   ```

   The packages are copied next to the Windows installer and `latest.json`
   gains an entry for each.

5. **Publish.** Create the GitHub release for tag `v1.2.3` and upload every
   file from `src-tauri\target\release\bundle\release`.

## What `latest.json` holds

Each system asks for `<system>-<processor>-<package kind>` first and then
for `<system>-<processor>`:

| Entry | File | Used by |
| --- | --- | --- |
| `windows-x86_64` | `TalkSIP_<v>_x64-setup.exe` | Windows installs |
| `linux-x86_64-appimage`, `linux-x86_64` | `TalkSIP_<v>_amd64.AppImage` | AppImage (replaces the file in place) |
| `linux-x86_64-deb` | `TalkSIP_<v>_amd64.deb` | .deb installs (asks for the administrator password) |
| `darwin-aarch64` | `TalkSIP_<v>_aarch64.app.tar.gz` | Macs with Apple silicon |
| `darwin-x86_64` | `TalkSIP_<v>_x64.app.tar.gz` | Intel Macs |

The `.dmg` files are for people to download; the updater does not use them.

A system left out of `latest.json` is simply not offered that update, so a
Windows-only release remains possible: skip steps 3 and 4.

Every download is checked against the public key built into the app
(`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`) before it is
installed, on every system.
