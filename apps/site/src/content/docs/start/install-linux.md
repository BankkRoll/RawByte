---
title: Install on Linux
description: Install Rawbyte from a DEB, RPM, AppImage or Flatpak package, check the requirements, and fix common problems.
section: Start
order: 5
---

This page explains which Linux package to choose and how to install it. Rawbyte runs on Ubuntu, Debian and Fedora, on GNOME and KDE Plasma, with Wayland or X11.

## Before you start

| System | Versions                 |
| ------ | ------------------------ |
| Ubuntu | 22.04, 24.04 and 26.04   |
| Debian | 12                       |
| Fedora | The two current releases |

Install the current system updates first. Rawbyte draws its window with WebKitGTK 4.1 in version 2.50 or later, and older systems receive that version as an update.

Rawbyte keeps passwords and keys in the Secret Service, which GNOME Keyring and KWallet provide. Desktop installations usually have one of them.

## Choose a package

| Package  | Choose it if                                                                                                      |
| -------- | ----------------------------------------------------------------------------------------------------------------- |
| DEB      | You use Ubuntu or Debian                                                                                          |
| RPM      | You use Fedora                                                                                                    |
| AppImage | You want one file that runs without an installation                                                               |
| Flatpak  | You prefer isolated apps. The isolation limits access to other programs, so not every capture source is available |

## Install

Download the package for your processor from the [latest release](https://github.com/BankkRoll/RawByte/releases/latest) and [verify it](/docs/start/verify-a-download/). In the commands below, replace the file name with the one you downloaded.

On Ubuntu and Debian:

```bash
sudo apt install ./rawbyte.deb
```

On Fedora:

```bash
sudo dnf install ./rawbyte.rpm
```

For the AppImage:

```bash
chmod +x rawbyte.AppImage
./rawbyte.AppImage
```

For the Flatpak:

```bash
flatpak install --user ./rawbyte.flatpak
```

The release page also shows how to add the package repository for your distribution. Rawbyte then updates together with your system.

## The first start

Rawbyte guides you through four steps: a project, its scope, the certificate with the test browser, and an optional AI provider. Each step tests itself and shows **Working**, **Needs action** or **Skipped**. You can skip a step, leave, and come back.

The sample project works offline and holds traffic from a practice lab, if you only want to look around.

## When something goes wrong

| What you see                           | What to do                                                                                               |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `webkit2gtk-4.1` is missing or too old | Install all system updates, then try again. On Ubuntu 22.04, the first version of the package is too old |
| Rawbyte cannot reach the keychain      | Start GNOME Keyring or KWallet, unlock it and restart Rawbyte                                            |
| The AppImage does not start            | Check that the file is executable. Some systems also need the FUSE 2 library                             |
| A shortcut does not work on Wayland    | The desktop may keep it for itself. Choose another one in [Settings](/docs/reference/settings/)          |
| Text or windows have the wrong size    | Set the scaling in your desktop, then restart Rawbyte                                                    |

[Troubleshooting](/docs/guides/troubleshooting/) covers problems after the installation.

## Next step

[Set up HTTPS capture](/docs/start/certificate-setup/), then run [your first test](/docs/start/first-test/) on a practice app.
