---
title: Uninstall completely
description: Remove Rawbyte with its certificate, proxy settings, secrets and projects from Windows, macOS, Linux and test devices.
section: Start
order: 11
---

Removing the app is quick. Removing everything it touched takes a few more steps, because Rawbyte never deletes your projects by accident. Follow this page in order.

## 1. Undo the system changes

Do this while Rawbyte is still installed:

1. Stop the proxy. Rawbyte restores the proxy setting that your system had before.
2. Remove the certificate under **Settings**, then **Proxy**. Rawbyte looks into each store and confirms that the certificate is gone.
3. Remove the certificate or profile from phones, emulators and other computers that you tested with.
4. Delete the stored identities and the API keys of AI providers. This removes their secrets from the keychain.

If you connected a [remote engine](/docs/guides/self-host-engine/) or a [callback listener](/docs/guides/self-host-callbacks/), remove it from its server too.

## 2. Keep or delete your projects

Your projects stay on the disk after you uninstall. Check what your contract says about keeping data from a test. Then either back the projects up to an encrypted disk, or delete them for good in Rawbyte. Also delete exports, backups and copies in other places.

> [!WARNING]
> A project contains live passwords and private traffic. Do not leave an old one lying around.

## 3. Uninstall the app

- **Windows:** open **Settings**, then **Apps**, then **Installed apps**. Find Rawbyte and choose **Uninstall**.
- **macOS:** move Rawbyte from **Applications** to the Trash. If you used Homebrew, uninstall it there.
- **Ubuntu and Debian:** run `sudo apt remove` with the name of the package.
- **Fedora:** run `sudo dnf remove` with the name of the package.
- **Flatpak:** run `flatpak uninstall` with the name of the app.
- **AppImage:** delete the file.

If the certificate or the proxy setting is still there, the uninstaller offers to remove the certificate and to restore the proxy. Accept both.

## 4. Delete the settings

The app keeps its settings in a folder of your user account. Its name is `io.github.bankkroll.rawbyte`, in the usual place for settings:

| System  | Folder                          |
| ------- | ------------------------------- |
| Windows | `%APPDATA%`                     |
| macOS   | `~/Library/Application Support` |
| Linux   | `~/.config`                     |

Delete the folder if you do not plan to come back.

## Check the result

1. Open a website in your everyday browser. If it loads, the proxy setting is back to normal.
2. Look for a Rawbyte certificate in the certificate store: `certmgr.msc` on Windows, **Keychain Access** on macOS, and the certificate settings of Firefox. There should be none.
3. Search the keychain for entries of Rawbyte.

## If the internet does not work afterwards

The system may still point to a proxy that no longer runs. Open the network settings, find the proxy, and turn it off:

- **Windows:** **Settings**, **Network & internet**, **Proxy**
- **macOS:** **System Settings**, **Network**, your connection, **Details**, **Proxies**
- **GNOME:** **Settings**, **Network**, **Network Proxy**
- **KDE:** **System Settings**, **Proxy**
