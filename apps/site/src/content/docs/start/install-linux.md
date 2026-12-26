---
title: Install on Linux
description: Install Rawbyte from a DEB, RPM, AppImage or Flatpak package, check the requirements, and fix common problems.
section: Start
order: 5
---

:::facts

- **Ubuntu** 22.04, 24.04 and 26.04
- **Debian** 12
- **Fedora** The two current releases
- **Desktop** GNOME or KDE Plasma, with Wayland or X11
- **Passwords and keys** Go into the Secret Service, which GNOME Keyring and KWallet provide. Desktop installations usually have one of them

:::

::::steps

## Update the system

Install the current system updates first. Rawbyte draws its window with WebKitGTK 4.1 in version 2.50 or later, and older systems receive that version as an update.

## Choose a package

| Package  | Choose it if                                                                                                      |
| -------- | ----------------------------------------------------------------------------------------------------------------- |
| DEB      | You use Ubuntu or Debian                                                                                          |
| RPM      | You use Fedora                                                                                                    |
| AppImage | You want one file that runs without an installation                                                               |
| Flatpak  | You prefer isolated apps. The isolation limits access to other programs, so not every capture source is available |

Download it for your processor from the [latest release](https://github.com/BankkRoll/RawByte/releases).

## Check it before you install it

Follow [Verify a download](/docs/start/verify-a-download/). Package tools do not know who built a downloaded file, so this check is yours.

## Install

Replace the file name with the one you downloaded.

Ubuntu and Debian:

```bash
sudo apt install ./rawbyte.deb
```

Fedora:

```bash
sudo dnf install ./rawbyte.rpm
```

Flatpak:

```bash
flatpak install --user ./rawbyte.flatpak
```

AppImage, which also starts Rawbyte:

```bash
chmod +x rawbyte.AppImage
./rawbyte.AppImage
```

## Start Rawbyte

Open **Rawbyte** from your list of apps, or run the AppImage.

:::result

The [welcome screen](/docs/start/app-tour/#the-welcome-screen), which asks a few questions once.

:::

::::

## Install from a package repository

The release page shows how to add the repository for your distribution. Rawbyte then updates together with your system.

## When something goes wrong

| What you see                           | What to do                                                                                               |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `webkit2gtk-4.1` is missing or too old | Install all system updates, then try again. On Ubuntu 22.04, the first version of the package is too old |
| Rawbyte cannot reach the keychain      | Start GNOME Keyring or KWallet, unlock it and restart Rawbyte                                            |
| The AppImage does not start            | Check that the file is executable. Some systems also need the FUSE 2 library                             |
| A shortcut does not work on Wayland    | The desktop may keep it for itself. Choose another one in [Settings](/docs/reference/settings/)          |
| Text or windows have the wrong size    | Set the scaling in your desktop, then restart Rawbyte                                                    |

[Troubleshooting](/docs/guides/troubleshooting/) covers problems after the installation.

## Next

[Set up HTTPS capture](/docs/start/certificate-setup/), then run [your first test](/docs/start/first-test/). When you no longer need Rawbyte, [uninstall it](/docs/start/uninstall/).
