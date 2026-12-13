# Code signing policy

**Status (2026-10-07): Locust's Windows installer is not signed yet.** Windows
shows its "unknown publisher" warning when you install it, because the
installer carries no trusted signature, not because anything in it is
unsafe: choose **More info**, then **Run anyway**. This page is the policy
Locust follows to get it signed, and will follow once it is.

SignPath Foundation reviewed Locust on 2026-10-05 and asked it to reapply once
it has more public adoption (stars, forks, independent mentions); the
foundation signs projects that already have that visibility. Locust will
reapply then.

## Why

Locust runs AI coding agents on your own machine with the permissions you
give them. A signature on the installer lets Windows, and you, check that
the file you downloaded is the one this project built, byte for byte, and
that nobody changed it on the way.

## What is signed

Inside the Windows build, three files carry a signature: the application
executable (`Locust.exe`), its uninstaller, and the installer itself
(`Locust-<version>-setup.exe`). The macOS build is not covered by this
policy. Until a Mac developer account exists it is signed ad hoc, which names
no publisher, and it is not notarized, so macOS refuses the first open, since
Apple has not checked the app. Close that message, open **System Settings ›
Privacy & Security** (on macOS 12, **System Preferences › Security &
Privacy**), and press **Open Anyway** beside Locust.

## Updates carry Locust's own signature

Since 13 Dec 2026, a copy of Locust installs an update only when it is
signed with Locust's own key. That key is an Ed25519 key kept on the one Mac
that publishes Locust. It never leaves that Mac and is not in this
repository.

When a release is published, each file a copy updates itself from is signed
(`_tools/update-signature.mjs`): the two Mac disk images, the Windows
installer and the Linux AppImage. The signature covers a short text that
names the version, the file's name and its SHA-256. The app holds the public
half (`apps/desktop/src/main/update-signature.ts`).

- On a Mac, the signature goes in the Mac release list beside the image's
  size and SHA-256. The app checks the signature before it downloads
  anything, then checks the download against the SHA-256 the signature
  names.
- On Windows and Linux, the signature goes up as `<file>.sig` beside the
  installer or the AppImage, before the feed file names that file. Once the
  download is done, the app checks it against that signature, and offers
  Restart and install only if it holds. It checks the bytes again just before
  the installer runs (`apps/desktop/src/main/own-key-updaters.ts`). A
  download with no signature, or a wrong one, is deleted, and Settings says:
  "The update is not signed with Locust's own key, so it was not installed."

So whoever changes the download site alone cannot put anything on a copy of
Locust.

This is not an Apple or Windows signature. The first-open warnings above
still apply to a file you download yourself. The `.deb` and `.rpm` packages
are not signed this way: a copy installed from one never installs an update
itself, and points you at the new package instead.

The public half (Ed25519, DER SubjectPublicKeyInfo, base64):

    MCowBQYDK2VwAyEAHWP02p/u5jHfO5MeVc4lByOacJNcNQA4HbaYkY/jHCE=

## The certificate

Locust applies to [SignPath Foundation](https://signpath.org), which signs
open-source projects at no cost. The signing key lives on the foundation's
hardware security module and never leaves it; Locust's maintainers never
hold the key. The publisher shown by Windows is the foundation's, and the
certificate names this project.

Once signing is in place, this page and the project's homepage carry the
foundation's attribution: "Free code signing provided by SignPath.io,
certificate by SignPath Foundation." Until then nothing here is signed.

## How a release is built and signed

1. A release is a commit on `main` of the public repository,
   `StopBanning/locust`, where Locust is developed in the
   open since 0.647.
2. GitHub Actions builds the installer from that commit on a clean
   `windows-latest` runner (`.github/workflows/ci.yml`). The build uses no
   secrets and signs into no provider.
3. The build submits the installer to SignPath. Nothing is signed that was
   not built by that workflow from that commit.
4. A maintainer approves the signing request by hand, for every release.
   There is no automatic approval.
5. The signed installer, its block map and `latest.yml` are what the
   release publishes, so the app's updater installs the signed file.

Until SignPath accepts the project, step 3 and 4 do not run and the
workflow produces an unsigned build.

## Roles

| Role | Who |
| --- | --- |
| Committers and reviewers | Colin McCarthy |
| Approvers | Colin McCarthy |

A solo project at present: the reviewer and the approver are the same
person. Every member of the project uses two-factor authentication on
GitHub and on SignPath.

## Privacy

Locust does not collect or transmit information about you. On launch it
asks GitHub whether a newer version exists. Your messages to AI agents go to
the provider you signed in with, through that provider's own command-line
tool, only when you send them. Nothing else leaves your machine unless you
ask for it. See [SECURITY.md](../SECURITY.md).

## Reporting a tampered or suspicious binary

If an installer or executable claiming to be Locust fails its signature
check, or was not downloaded from this project's GitHub releases, report it
through the channel in [SECURITY.md](../SECURITY.md). Do not run it.
