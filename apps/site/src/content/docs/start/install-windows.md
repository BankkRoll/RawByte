---
title: Install on Windows
description: Install Rawbyte on Windows 10 or 11, open it for the first time, and fix the problems that can stop the installer.
section: Start
order: 3
---

This page takes you from the download to the open app on Windows. It takes a few minutes and does not change your proxy settings or install a certificate. Those steps come later, and only when you ask for them.

## Before you start

You need Windows 10 22H2 or Windows 11, on an x64 or ARM64 processor. To see which one you have, open **Settings**, then **System**, then **About**, and look at **System type**.

## Install with the installer

1. Open the [latest release](https://github.com/BankkRoll/RawByte/releases/latest) and download the Windows installer for your processor.
2. [Verify the download](/docs/start/verify-a-download/).
3. Open the file and follow the installer. If Microsoft Edge WebView2 is missing, the installer adds it. Rawbyte uses it to draw its window.
4. Open **Rawbyte** from the Start menu.

The installer is signed. When Windows asks whether to allow it, check the publisher that it shows. If Windows calls the publisher unknown, stop and [verify the file](/docs/start/verify-a-download/) again.

## Install with WinGet

Rawbyte is also in WinGet, the package manager of Windows. The release page shows the current command. WinGet downloads the same signed installer and checks its hash for you.

## The first start

Rawbyte guides you through four steps. Each one tests itself and shows **Working**, **Needs action** or **Skipped**. You can skip a step, leave, and come back.

1. Create or open a project.
2. Add the scope.
3. Install the certificate and open the test browser. See [Set up HTTPS capture](/docs/start/certificate-setup/).
4. Connect an AI provider, or skip it. Everything works without AI.

No target of your own at hand? Choose the sample project. It works offline and holds traffic from a practice lab.

## When something goes wrong

| What you see                                       | What to do                                                                                                               |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Windows protected your PC, or an unknown publisher | Do not continue. Delete the file, download it again from the release page and verify it                                  |
| The installer says the processor is not supported  | Download the file for the other processor type, x64 or ARM64                                                             |
| The window stays empty or closes at once           | Update Microsoft Edge WebView2, restart Windows and open Rawbyte again                                                   |
| The installer reports an older version             | A newer Rawbyte is already installed. Older versions do not replace newer ones, because they could have known weaknesses |
| A security product blocks Rawbyte                  | Verify the file first. If it is genuine, ask whoever manages the computer to allow it                                    |

[Troubleshooting](/docs/guides/troubleshooting/) covers problems after the installation.

## Next step

Run [your first test](/docs/start/first-test/) on a practice app, or learn how to [update](/docs/start/updates/) and [uninstall](/docs/start/uninstall/).
