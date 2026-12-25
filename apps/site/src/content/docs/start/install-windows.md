---
title: Install on Windows
description: Download, check and install Rawbyte on Windows 10 or 11, and understand the warnings that Windows shows for it.
section: Start
order: 3
---

This page takes you from the download to the open app on Windows. The installation needs no administrator rights and changes no proxy or certificate setting.

## Before you start

You need Windows 10 22H2 or Windows 11, on an x64 or ARM64 processor. To see which one you have, open **Settings**, then **System**, then **About**, and look at **System type**.

## 1. Download and check the file

1. Open the [latest release](https://github.com/BankkRoll/RawByte/releases/latest) and download the Windows installer for your processor.
2. [Verify the download](/docs/start/verify-a-download/) **before you open it**. The checksum shows that the file is complete, and the build provenance shows that it was built from the public source code.

Do not skip the second step. Windows cannot tell you who made this file, but the provenance can.

## 2. Open the installer

Windows shows **Windows protected your PC** when you open it. This is Microsoft Defender SmartScreen, and the message is expected: Rawbyte has no paid Microsoft-recognized certificate, so Windows has no publisher to show. SmartScreen then judges the file alone, and [each new version starts without a reputation](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation).

If the checksum and the provenance were right, choose **Run anyway**. You may have to choose **More info** first. If you did not check the file, or if a check failed, close the message and delete the file.

On a computer that a company manages, the way to continue can be missing. Ask the people who manage it.

## 3. Install

The installer has one page. It shows the version and the folder, and offers a shortcut on the desktop.

- Rawbyte is installed for your account only, in `%LOCALAPPDATA%\Programs\Rawbyte`. You can choose another folder.
- If Microsoft Edge WebView2 is missing, the installer adds it, which needs an internet connection. Rawbyte uses it to draw its window. Current Windows versions already have it.

Then open **Rawbyte** from the Start menu. A [welcome screen](/docs/start/app-tour/#the-welcome-screen) asks a few questions once.

## If Smart App Control blocks Rawbyte

Smart App Control is a separate protection in Windows 11. While it is on, it [blocks programs](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview) that have no recognized signature and that Microsoft does not know. There is [no exception for a single app](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003), so Rawbyte may not run on such a computer at all. A new version can be blocked even if the one before it ran.

To see whether it is on, open **Settings**, then **Windows Security**, then **App & browser control**.

Leave the protection on. Use Rawbyte on another computer instead, such as one that you keep for security testing.

## Install with WinGet

Rawbyte is also in WinGet, the package manager of Windows. The release page shows the current command. WinGet downloads the same installer and compares its hash with the package entry.

## Update or repair

Run a newer installer to update, or the same one to repair. Projects, settings and passwords stay as they are. An installer with an older version changes nothing, because old versions can have weaknesses that are already fixed. [Updates](/docs/start/updates/) explains the way back.

## When something goes wrong

| What you see                                           | What to do                                                                             |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| **This file is for computers with an ARM64 processor** | Download the file for x64                                                              |
| **A newer version is installed**                       | Nothing needs to be done. To go back anyway, uninstall Rawbyte first                   |
| **Rawbyte is running**                                 | Finish or stop your tests, close Rawbyte and try again                                 |
| WebView2 could not be installed                        | Check the internet connection, then start the installer again                          |
| The window stays empty or closes at once               | Update Microsoft Edge WebView2, restart Windows and open Rawbyte again                 |
| An antivirus program blocks Rawbyte                    | Verify the file. If it is genuine, ask whoever manages the computer to allow this file |

[Troubleshooting](/docs/guides/troubleshooting/) covers problems after the installation.

## Next step

[Set up HTTPS capture](/docs/start/certificate-setup/), then run [your first test](/docs/start/first-test/). When you no longer need Rawbyte, [uninstall it completely](/docs/start/uninstall/).
