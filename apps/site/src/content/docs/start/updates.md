---
title: Updates
description: How to update Rawbyte, what the updater checks before it installs anything, and what happens to your projects.
section: Start
order: 10
---

Keep Rawbyte up to date. The latest release is the one that receives security fixes. This page explains how an update works and what it does to your projects.

## Install an update

1. Save your work, and let running jobs finish or pause them.
2. Open **Settings**, then **General**, and find the updates.
3. Check for a new version, and read its release notes.
4. Install it. Rawbyte restarts and opens your last project.

An update never installs itself in the middle of a test. On Windows it needs no administrator rights.

If you installed Rawbyte with WinGet, Homebrew, or a Linux package repository, update it with the same tool.

## What the updater checks

An update could be an attack, so the updater trusts nothing that it downloads. Before it installs a file, it verifies:

- **the signature of the update**, with a key that is built into the app you already have
- **the version**, which must be newer than yours
- **the channel**, so that a preview release cannot arrive as a normal one

If one check fails, the update is refused, and your version stays as it is.

This key belongs to Rawbyte alone. Windows and macOS do not know it, so it does not change the [messages that they show](/docs/start/verify-a-download/#why-you-check-it-yourself). A new version can bring them back, because the system does not know the new file either. If you download a new version by hand, verify it again.

The check for a new version sends no project data. It does show your IP address to the server that hosts the release, like any download. [Settings](/docs/reference/settings/) has the options, and the [privacy policy](/privacy/) lists all connections.

## Your projects

A new version can use a newer project format. Rawbyte then:

1. checks whether it can convert the project
2. makes a backup copy of the database inside the project folder
3. converts the project when you open it

An older version cannot open a converted project. It says so and leaves the project unchanged. Make a full [backup](/docs/concepts/projects-and-storage/) before a major update if several computers use the same projects.

Packs are updated separately. See [Packs](/docs/packs/overview/).

## Going back

The updater and the Windows installer refuse older versions, because attackers use them to bring back fixed weaknesses. If a new version blocks your work, please [report it](https://github.com/BankkRoll/RawByte/issues).

To use an older version anyway, uninstall Rawbyte and keep your data, install the older version by hand, and open the backup of a project that was made before the update.

## When an update fails

| What you see                   | What to do                                                                                                                                                                |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| No new version is found        | Compare your version with the [release page](https://github.com/BankkRoll/RawByte/releases/latest). A company proxy may block the check                                   |
| The signature is not valid     | Do not install the file. Download it from the release page and [verify it](/docs/start/verify-a-download/). If that fails, [report it privately](/docs/project/security/) |
| The version is older           | You already have a newer version. Nothing needs to be done                                                                                                                |
| Windows blocks the new version | Smart App Control may be on. See [Install on Windows](/docs/start/install-windows/#if-smart-app-control-blocks-rawbyte)                                                   |
| The installation stops halfway | On Windows, run the installer from the release page again. It repairs the app and keeps your data. On other systems, install the new version by hand                      |
