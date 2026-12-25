---
title: Verify a download
description: Check that a Rawbyte file is complete, comes from the official release and was built from the public source code.
section: Start
order: 6
---

A workbench like Rawbyte sees passwords and private traffic, so make sure that you have the real one. This page shows three checks. The first takes a minute, and the others give stronger proof.

Always start from the official [release page](https://github.com/BankkRoll/RawByte/releases/latest). A file from another website can be changed, even if the site looks right.

## 1. Compare the checksum

A checksum is a fingerprint of the file. Calculate it and compare it with the value on the release page. In the commands, replace the name with that of your file.

On Windows, in PowerShell:

```text
Get-FileHash .\rawbyte-installer.exe -Algorithm SHA256
```

On macOS:

```bash
shasum -a 256 rawbyte.dmg
```

On Linux:

```bash
sha256sum rawbyte.deb
```

If one character differs, delete the file and download it again. If it differs a second time, do not open it, and [report it privately](/docs/project/security/).

> [!NOTE]
> A checksum shows that the file arrived as it was published. It does not show who published it. The next two checks do.

## 2. Check the signature

- **Windows:** right-click the file, choose **Properties**, then **Digital Signatures**. The signature must be valid.
- **macOS:** Gatekeeper checks the signature and the notarization when you open the app. You can also ask for the result:

```bash
spctl --assess --type execute --verbose /Applications/Rawbyte.app
```

- **Linux:** package managers check the signature of the repository. For a single file, use the checksum and the provenance.

## 3. Check where it was built

Every release has **build provenance**. This is a signed statement that names the source code and the build that produced the file. With it, you do not have to trust that somebody uploaded the right file by hand.

With the [GitHub command line](https://cli.github.com/) installed, run this on the downloaded file:

```bash
gh attestation verify rawbyte.deb --repo BankkRoll/RawByte
```

The command names the repository and the workflow. If it reports no matching statement, the file did not come from the official build.

## See what is inside

Each release includes a bill of materials in the formats CycloneDX and SPDX. It lists every package in the build with its version and license. You can load it into the tool that your organization uses to watch for known weaknesses.

## Later updates

The updater makes these checks for you. It accepts only a release with a valid signature from the channel that you chose, and it refuses an older version. See [Updates](/docs/start/updates/).
