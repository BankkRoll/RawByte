---
title: Install on macOS
description: Download, check and install Rawbyte on a Mac with Apple silicon or Intel, and allow it once in Privacy & Security.
section: Start
order: 4
---

This page takes you from the download to the open app on a Mac. The installation changes no network setting and adds no certificate. Rawbyte asks before it does either.

## Before you start

You need macOS 14 or later. Open the Apple menu and choose **About This Mac** to see your version, and whether the chip is from Apple or Intel.

## 1. Download and check the file

1. Open the [latest release](https://github.com/BankkRoll/RawByte/releases/latest) and download the DMG file for your chip.
2. [Verify the download](/docs/start/verify-a-download/) **before you open it**. The checksum shows that the file is complete, and the build provenance shows that it was built from the public source code.

Do not skip the second step. macOS cannot tell you who made this file, but the provenance can.

## 2. Install

1. Open the DMG file and drag **Rawbyte** to **Applications**.
2. Eject the disk image.

## 3. Allow it once

When you open Rawbyte for the first time, macOS says that Apple cannot check it for malicious software. The message is expected: Rawbyte is not registered with Apple's paid developer program, so Apple has not checked it and knows no developer name.

If the checksum and the provenance were right, [allow this one app](https://support.apple.com/en-us/102445):

1. Choose **Done** in the message. Do not choose **Move to Trash**.
2. Open **System Settings**, then **Privacy & Security**, and scroll down to **Security**.
3. Choose **Open Anyway** beside the name of Rawbyte. The button is there [for about an hour](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac) after you tried to open the app.
4. Confirm, and enter your login password.

macOS remembers this for Rawbyte only. All protections stay on for everything else. If you did not check the file, or if a check failed, delete it instead.

A Mac that a company manages can forbid this step. Ask the people who manage it.

## Install with Homebrew

Rawbyte is also available through Homebrew. The release page shows the current command. Homebrew downloads the same file and compares its hash. macOS can show the same message at the first start.

## The first start

A [welcome screen](/docs/start/app-tour/#the-welcome-screen) asks a few questions once.

> [!NOTE]
> Rawbyte keeps secrets in your login keychain. macOS can ask whether Rawbyte may use an entry that Rawbyte itself created. Choose **Always Allow** only if the window names Rawbyte.

## When something goes wrong

| What you see                            | What to do                                                                        |
| --------------------------------------- | --------------------------------------------------------------------------------- |
| **Open Anyway** is missing              | Try to open Rawbyte again, then go back to **Privacy & Security**                 |
| The app is damaged and cannot be opened | The file is incomplete or was changed. Delete it, download it again and verify it |
| The app needs a newer version of macOS  | Update to macOS 14 or later                                                       |
| The keychain asks again and again       | Unlock the login keychain in **Keychain Access**, then restart Rawbyte            |

Never turn off Gatekeeper, the protection that shows the first message, to open a file. The steps above allow one app and need nothing more.

## Next step

[Set up HTTPS capture](/docs/start/certificate-setup/), then run [your first test](/docs/start/first-test/). You can also learn how to [update](/docs/start/updates/) and [uninstall](/docs/start/uninstall/).
