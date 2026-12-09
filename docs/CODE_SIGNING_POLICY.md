# Code signing policy

Talk SIP has applied for free code signing for open-source projects from
[SignPath Foundation](https://signpath.org). Releases signed through that
program carry this attribution:

> Free code signing provided by [SignPath.io](https://about.signpath.io),
> certificate by [SignPath Foundation](https://signpath.org).

Until the application is accepted, releases are not code signed and Windows
shows an "unknown publisher" prompt the first time the installer runs.

## What gets signed

Only installers built by the
[Release build](../.github/workflows/release.yml) workflow, on GitHub-hosted
machines, from a tagged commit of this repository. The workflow builds
PJSIP and Opus from their pinned public releases and the app from this
source; nothing is built on a developer's computer and uploaded.

## Roles

| Role | Who | What they do |
|---|---|---|
| Committers and reviewers | [@digicreed](https://github.com/digicreed) | Write and review changes, including the build scripts |
| Approvers | [@digicreed](https://github.com/digicreed) | Approve each release for signing |

Everyone with these roles signs in to GitHub and SignPath with multi-factor
authentication.

## Privacy

Talk SIP has no accounts of its own, no analytics and no advertising. It
contacts other computers only for these purposes:

- **Calls and messages.** It connects to the SIP server of each account you
  add, and to the STUN server if you set one, to register, place and
  receive calls, and send messages.
- **Updates.** At startup, and when you choose "Check for updates", it asks
  GitHub for the latest release of this repository. Updates are downloaded
  from GitHub only when you choose to install them.
- **Connection status.** Every 10 seconds it opens and closes a connection
  to public DNS servers (1.1.1.1, 8.8.8.8 and 9.9.9.9) to tell you whether
  your internet is working. No data is sent over those connections.

Account passwords are stored in the Windows Credential Manager. Call
history, contacts, messages and settings stay in files on your computer.

## Reporting a problem

If you believe a signed release of Talk SIP misbehaves or violates this
policy, open an issue at
<https://github.com/digicreed/talksip/issues>.
