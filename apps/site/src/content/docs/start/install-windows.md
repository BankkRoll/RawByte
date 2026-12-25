---
title: Install on Windows
description: Download, check and install Rawbyte on Windows 10 or 11, and understand the warnings that Windows shows for it.
section: Start
order: 3
---

:::facts

- **System** Windows 10 22H2 or Windows 11
- **Processor** x64 or ARM64. **Settings**, **System**, **About** shows yours as **System type**
- **Rights** Your own account is enough. No administrator is needed
- **Changes** One folder and a Start menu entry. No proxy and no certificate

:::

::::steps

## Download the installer

Open the [latest release](https://github.com/BankkRoll/RawByte/releases/latest) and take the Windows installer for your processor.

## Check it before you open it

Follow [Verify a download](/docs/start/verify-a-download/). It compares the checksum and looks up the build provenance.

Windows cannot tell you who made this file. The provenance can: it names the public source code that the file was built from.

## Open it

Windows shows **Windows protected your PC**. If both checks were right, choose **Run anyway**. You may have to choose **More info** first. If a check failed, delete the file.

:::details Why does Windows warn me?

The message comes from Microsoft Defender SmartScreen. Rawbyte has no paid certificate that Microsoft recognizes, so Windows has no publisher to show. [Each new version starts without a reputation](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation), so the message comes back with an update.

On a computer that a company manages, the way to continue can be missing. Ask the people who manage it.

:::

## Install

Keep the folder or choose another one, and decide whether you want a shortcut on the desktop. The usual folder is `%LOCALAPPDATA%\Programs\Rawbyte`.

If Microsoft Edge WebView2 is missing, the installer downloads it. Rawbyte draws its window with it, and current Windows versions already have it.

## Start Rawbyte

Open **Rawbyte** from the Start menu.

:::result

The [welcome screen](/docs/start/app-tour/#the-welcome-screen), which asks a few questions once.

:::

:::figure welcome

The first of four steps at the first start.

:::

::::

## If Smart App Control blocks Rawbyte

Rawbyte may not run at all while Smart App Control is on. This protection of Windows 11 [blocks programs](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview) that have no recognized signature and that Microsoft does not know. There is [no exception for a single app](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003), and a new version can be blocked even if the last one ran.

**Settings**, **Windows Security**, **App & browser control** shows whether it is on.

> [!WARNING]
> Leave the protection on. Use Rawbyte on another computer instead, such as one that you keep for security testing.

## Install with WinGet

The release page shows the current command. WinGet downloads the same installer and compares its hash with the package entry.

## Update or repair

Run a newer installer to update, or the same one to repair. Projects, settings and passwords stay.

An older installer changes nothing, because old versions can have weaknesses that are already fixed. [Updates](/docs/start/updates/) explains the way back.

## When something goes wrong

| What you see                                           | What to do                                                                             |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| **This file is for computers with an ARM64 processor** | Download the file for x64                                                              |
| **A newer version is installed**                       | Nothing. To go back anyway, uninstall Rawbyte first                                    |
| **Rawbyte is running**                                 | Finish or stop your tests, close Rawbyte and try again                                 |
| WebView2 could not be installed                        | Check the internet connection, then start the installer again                          |
| The window stays empty or closes at once               | Update Microsoft Edge WebView2, restart Windows and open Rawbyte again                 |
| An antivirus program blocks Rawbyte                    | Verify the file. If it is genuine, ask whoever manages the computer to allow this file |

## Next

[Set up HTTPS capture](/docs/start/certificate-setup/), then run [your first test](/docs/start/first-test/). When you no longer need Rawbyte, [uninstall it](/docs/start/uninstall/).
