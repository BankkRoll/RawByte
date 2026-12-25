---
title: Supported systems
description: Operating systems and processors that Rawbyte supports, how closely each one is tested, and what differs between them.
section: Reference
order: 13
---

This page lists the systems on which Rawbyte runs, and how closely each one is tested. The install guides cover [Windows](/docs/start/install-windows/), [macOS](/docs/start/install-macos/) and [Linux](/docs/start/install-linux/).

## Systems

| System  | Versions                    | Processors           |
| ------- | --------------------------- | -------------------- |
| Windows | Windows 10 22H2, Windows 11 | x64, ARM64           |
| macOS   | 14 or later                 | Apple silicon, Intel |
| Ubuntu  | 22.04, 24.04, 26.04         | x64, ARM64           |
| Debian  | 12                          | x64, ARM64           |
| Fedora  | The two current releases    | x64, ARM64           |

Linux needs WebKitGTK 4.1 in version 2.50 or later, which may require the current system updates. GNOME and KDE Plasma are supported, with Wayland or X11. 32-bit systems are not supported.

## Support levels

| Level       | Systems                                               | Meaning                                                       |
| ----------- | ----------------------------------------------------- | ------------------------------------------------------------- |
| Tier 1      | Windows x64, macOS on Apple silicon, Ubuntu 24.04 x64 | Built and tested on every change. A failure blocks the change |
| Tier 2      | The other systems in the table                        | Built on every change, and tested by hand before a release    |
| Best effort | Other distributions and desktops                      | May work. Fixes are welcome                                   |

## Differences between systems

Each system isolates programs in its own way, and some capture sources depend on the system:

- iOS simulators run on macOS only.
- The Flatpak package limits access to other programs, so not every capture source is available in it.
- On Wayland, the desktop decides about shortcuts that work outside the window.
- Rawbyte uses the keychain of the system: Credential Manager on Windows, the login keychain on macOS, and the Secret Service on Linux.

If something fails on a supported system, please [report it](https://github.com/BankkRoll/RawByte/issues).

## Why the web view matters

Rawbyte draws its window with the web view of the system: WebView2 on Windows, WebKit on macOS and WebKitGTK on Linux. This keeps the app small, but it also means that security updates of the web view come with your system. Keep the system updated.
