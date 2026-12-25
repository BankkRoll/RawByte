---
title: Install on macOS
description: Install Rawbyte on a Mac with Apple silicon or Intel, open it for the first time, and fix common problems.
section: Start
order: 4
---

This page takes you from the download to the open app on a Mac. The installation itself changes no network setting and adds no certificate. Rawbyte asks before it does either.

## Before you start

You need macOS 14 or later. Open the Apple menu and choose **About This Mac** to see your version, and whether the chip is from Apple or Intel.

## Install with the disk image

1. Open the [latest release](https://github.com/BankkRoll/RawByte/releases/latest) and download the DMG file for your chip.
2. [Verify the download](/docs/start/verify-a-download/).
3. Open the DMG file and drag **Rawbyte** to **Applications**.
4. Eject the disk image, then open Rawbyte from Applications.

The app is signed and notarized, which means that Apple checked it for known malware. macOS asks once whether you want to open an app from the internet. Choose **Open**.

## Install with Homebrew

Rawbyte is also available through Homebrew. The release page shows the current command. Homebrew downloads the same file and checks its hash.

## The first start

Rawbyte guides you through four steps. Each one tests itself and shows **Working**, **Needs action** or **Skipped**. You can skip a step, leave, and come back.

1. Create or open a project.
2. Add the scope.
3. Install the certificate and open the test browser. macOS asks for your password when a certificate is added. See [Set up HTTPS capture](/docs/start/certificate-setup/).
4. Connect an AI provider, or skip it. Everything works without AI.

Choose the sample project if you only want to look around. It works offline and holds traffic from a practice lab.

> [!NOTE]
> Rawbyte keeps secrets in your login keychain. macOS can ask whether Rawbyte may use an entry that Rawbyte itself created. Choose **Always Allow** only if the window names Rawbyte.

## When something goes wrong

| What you see                            | What to do                                                                        |
| --------------------------------------- | --------------------------------------------------------------------------------- |
| The app is damaged and cannot be opened | The file is incomplete or was changed. Delete it, download it again and verify it |
| The developer cannot be verified        | The file does not come from an official release. Do not open it                   |
| The app needs a newer version of macOS  | Update to macOS 14 or later                                                       |
| The keychain asks again and again       | Unlock the login keychain in **Keychain Access**, then restart Rawbyte            |

Do not turn off Gatekeeper, the check that shows these messages, to make a file open. An official file does not need it.

## Next step

Run [your first test](/docs/start/first-test/) on a practice app, or learn how to [update](/docs/start/updates/) and [uninstall](/docs/start/uninstall/).
