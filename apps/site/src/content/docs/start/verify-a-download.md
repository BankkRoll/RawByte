---
title: Verify a download
description: Check the checksum and the build provenance of a Rawbyte file before you open it, on Windows, macOS or Linux.
section: Start
order: 6
---

A workbench like Rawbyte sees passwords and private traffic, so make sure that you have the real one. Make these two checks **before you open the file**. The first takes a minute, and the second gives the stronger proof.

Always start from the official [release page](https://github.com/BankkRoll/RawByte/releases/latest). A file from another website can be changed, even if the site looks right.

## Why you check it yourself

Windows and macOS recognize an app by a certificate that its developer pays for and renews. Rawbyte is free and has none, so both systems warn you that they do not know the publisher. The warning says nothing good or bad about the file. It leaves the question open, and the checks below answer it.

They also answer more than a certificate does. A certificate names somebody who paid for it. Provenance names the exact source code and the build.

::::::steps

## Compare the checksum

A checksum is a fingerprint of the file. Calculate it and compare it with the value on the release page. In the command, replace the name with that of your file:

::::tabs

:::tab Windows

```text
Get-FileHash .\rawbyte-installer.exe -Algorithm SHA256
```

:::

:::tab macOS

```bash
shasum -a 256 rawbyte.dmg
```

:::

:::tab Linux

```bash
sha256sum rawbyte.deb
```

:::

::::

If one character differs, delete the file and download it again. If it differs a second time, do not open it, and [report it privately](/docs/project/security/).

> [!NOTE]
> A checksum shows that the file arrived as it was published. It does not show who published it. The next check does.

## Check where it was built

Every release has **build provenance**. This statement names the source code and the build that produced the file, and GitHub keeps it apart from the file. With it, you do not have to trust that somebody uploaded the right file by hand.

Install the [GitHub command line](https://cli.github.com/) and sign in to it. Then run this on the downloaded file:

```bash
gh attestation verify rawbyte.deb --repo BankkRoll/RawByte
```

The command calculates the hash of your file, looks for a statement about exactly this hash, and checks that it comes from a build of the repository. If it reports no matching statement, the file did not come from the official build. Delete it.

## Open it

Your system still shows its warning, because it does not know about your checks. Continue only if both were right:

- [Windows](/docs/start/install-windows/): **Windows protected your PC**, and what Smart App Control does
- [macOS](/docs/start/install-macos/): **Privacy & Security**, for this one app
- [Linux](/docs/start/install-linux/): usually no message at all for a downloaded package

You never have to turn off a protection of your system for Rawbyte. If a guide on another website tells you to, do not follow it.

::::::

## See what is inside

Each release includes a bill of materials in the formats CycloneDX and SPDX. It lists every package in the build with its version and license. You can load it into the tool that your organization uses to watch for known weaknesses.

You can also [build Rawbyte from source](/docs/project/build-from-source/).

## Later updates

The updater in the app has a key of its own. It accepts only an update that was signed with the matching key, and refuses an older version. See [Updates](/docs/start/updates/).
