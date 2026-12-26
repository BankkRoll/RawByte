---
title: Uninstall completely
description: Remove Rawbyte from Windows, macOS or Linux, and decide about its settings, passwords, certificate and projects.
section: Start
order: 11
nav: Uninstall
---

Removing the app is quick. Your data stays until you decide otherwise, because a project can be the only evidence of a test.

## Before you uninstall

1. Finish or stop your tests, and close Rawbyte. It restores the proxy setting that your system had before.
2. Check what your contract says about keeping data from a test. Back up what you have to keep, to an encrypted disk.
3. Remove the certificate or profile from Firefox, Java, phones, emulators and other computers that you tested with. Rawbyte cannot reach them later.
4. If you set up a [remote engine](/docs/guides/self-host-engine/) or a [callback listener](/docs/guides/self-host-callbacks/), remove it from its server too.

## Windows

Open **Settings**, **Apps**, **Installed apps**, find Rawbyte and choose **Uninstall**. The program is removed, and the uninstaller lists what else it found. Nothing is ticked, so without a choice all of it stays:

| Choice                            | What is deleted                                                             | What you lose                                                                            |
| --------------------------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| **Settings**                      | The two settings folders [below](#where-the-data-is)                        | Appearance, AI setup and confirmed scopes. A project that stays asks for its scope again |
| **Passwords and keys in Windows** | The entries of Rawbyte in Credential Manager                                | Logins, API keys, and this computer's access to encrypted projects                       |
| **Certificate for HTTPS capture** | The certificate in Windows and its private key. Windows asks you once more  | HTTPS capture, until you set it up again                                                 |
| **Projects**                      | The projects in the `Rawbyte` folder, for good and not into the Recycle Bin | All traffic, findings and evidence in them. You confirm this a second time               |

> [!WARNING]
> If you delete the passwords and keep an encrypted project, this computer can no longer open it. You then need its passphrase or its recovery key. Without either one, the project is lost for good.

The uninstaller does not touch projects in other folders. At the end it tells you what is left, and what it could not remove.

## macOS and Linux

On these systems nothing of Rawbyte runs when the app is removed, so delete the data in Rawbyte first, as far as you want to.

::::steps

### Remove the certificate

Open **Settings**, **Proxy** and remove it. Rawbyte looks into the store and confirms that it is gone.

### Delete the passwords and keys

Delete the stored identities and the API keys of AI providers. This removes them from the keychain.

### Delete projects

Delete those that you no longer need. They are gone for good.

### Remove the app

| Installed as        | How to remove it                                                                          |
| ------------------- | ----------------------------------------------------------------------------------------- |
| macOS app           | Move Rawbyte from **Applications** to the Trash. If you used Homebrew, uninstall it there |
| DEB, Ubuntu, Debian | Run `sudo apt remove` with the name of the package                                        |
| RPM, Fedora         | Run `sudo dnf remove` with the name of the package                                        |
| Flatpak             | Run `flatpak uninstall` with the name of the app                                          |
| AppImage            | Delete the file                                                                           |

::::

Settings and projects stay in your account. If you do not plan to come back, delete their folders by hand.

## Where the data is

Projects are in the folder `Rawbyte` in your home folder, unless you chose another place. Settings and engine data, such as confirmed scopes and logs, are in folders with the name `io.github.bankkroll.rawbyte`:

| System  | Settings                        | Engine data      |
| ------- | ------------------------------- | ---------------- |
| Windows | `%APPDATA%`                     | `%LOCALAPPDATA%` |
| macOS   | `~/Library/Application Support` | The same folder  |
| Linux   | `~/.config`                     | `~/.local/share` |

> [!WARNING]
> A project contains live passwords and private traffic. Do not leave an old one lying around.

## Check the result

1. Open a website in your everyday browser. If it loads, the proxy setting is back to normal.
2. Look for **Rawbyte Local Authority** in the certificate store: `certmgr.msc` on Windows, **Keychain Access** on macOS, and the certificate settings of Firefox. There should be none.
3. Search the keychain, or Credential Manager on Windows, for entries that begin with `Rawbyte`.

## If the internet does not work afterwards

The system may still point to a proxy that no longer runs. Open the network settings, find the proxy, and turn it off:

| System  | Where                                                                       |
| ------- | --------------------------------------------------------------------------- |
| Windows | **Settings**, **Network & internet**, **Proxy**                             |
| macOS   | **System Settings**, **Network**, your connection, **Details**, **Proxies** |
| GNOME   | **Settings**, **Network**, **Network Proxy**                                |
| KDE     | **System Settings**, **Proxy**                                              |
