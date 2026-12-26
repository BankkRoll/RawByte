---
title: Install on macOS
description: Download, check and install Rawbyte on a Mac with Apple silicon or Intel, and allow it once in Privacy & Security.
section: Start
order: 4
---

:::facts

- **System** macOS 14 or later
- **Processor** Apple silicon or Intel. **About This Mac** in the Apple menu shows your chip and version
- **Changes** One app in **Applications**. No network setting and no certificate. Rawbyte asks before it changes either

:::

::::steps

## Download the disk image

Open the [latest release](https://github.com/BankkRoll/RawByte/releases) and take the DMG file for your chip.

## Check it before you open it

Follow [Verify a download](/docs/start/verify-a-download/). It compares the checksum and looks up the build provenance.

macOS cannot tell you who made this file. The provenance can: it names the public source code that the file was built from.

## Install

Open the DMG file, drag **Rawbyte** to **Applications**, and eject the disk image.

## Allow it once

At the first start, macOS says that Apple cannot check Rawbyte for malicious software. This is expected. If both checks were right, [allow this one app](https://support.apple.com/en-us/102445). If a check failed, delete it.

1. Choose **Done** in the message, and not **Move to Trash**.
2. Open **System Settings**, **Privacy & Security**, and scroll down to **Security**.
3. Choose **Open Anyway** beside the name of Rawbyte. The button is there [for about an hour](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac) after you tried to open the app.
4. Confirm, and enter your login password.

macOS remembers this for Rawbyte only. All protections stay on for everything else.

:::details Why does macOS warn me?

Rawbyte is not registered with Apple's paid developer program. Apple has not checked it and knows no developer name.

A Mac that a company manages can forbid this step. Ask the people who manage it.

:::

## Start Rawbyte

Open **Rawbyte** from **Applications**.

:::result

The [welcome screen](/docs/start/app-tour/#the-welcome-screen), which asks a few questions once.

:::

::::

> [!WARNING]
> Never turn off Gatekeeper, the protection that shows the first message, to open a file. The steps above allow one app and need nothing more.

## If macOS asks about the keychain

Rawbyte keeps secrets in your login keychain. macOS can ask whether Rawbyte may use an entry that Rawbyte itself created. Choose **Always Allow** only if the window names Rawbyte.

## Install with Homebrew

The release page shows the current command. Homebrew downloads the same file and compares its hash. macOS can show the same message at the first start.

## When something goes wrong

| What you see                            | What to do                                                                        |
| --------------------------------------- | --------------------------------------------------------------------------------- |
| **Open Anyway** is missing              | Try to open Rawbyte again, then go back to **Privacy & Security**                 |
| The app is damaged and cannot be opened | The file is incomplete or was changed. Delete it, download it again and verify it |
| The app needs a newer version of macOS  | Update to macOS 14 or later                                                       |
| The keychain asks again and again       | Unlock the login keychain in **Keychain Access**, then restart Rawbyte            |

## Next

[Set up HTTPS capture](/docs/start/certificate-setup/), then run [your first test](/docs/start/first-test/). Later, you can [update](/docs/start/updates/) or [uninstall](/docs/start/uninstall/) Rawbyte.
