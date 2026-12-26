---
title: Updates
description: How to update Rawbyte, what the updater checks before it installs anything, and what happens to your projects.
section: Start
order: 10
---

Keep Rawbyte up to date. The latest release is the one that receives security fixes.

## Install an update

::::steps

### Finish your work

Save it, and let running jobs finish or pause them.

### Check for a new version

Open **Settings**, **General**, find the updates, and read the release notes.

### Install it

:::result

Rawbyte restarts and opens your last project.

:::

::::

An update never installs itself in the middle of a test. On Windows it needs no administrator rights.

If you installed Rawbyte with WinGet, Homebrew, or a Linux package repository, update it with the same tool.

## What happens to your projects

A new version can use a newer project format. Rawbyte then:

1. checks whether it can convert the project
2. makes a backup copy of the database inside the project folder
3. converts the project when you open it

An older version cannot open a converted project. It says so and leaves the project unchanged. If several computers use the same projects, make a full [backup](/docs/concepts/projects-and-storage/) before a major update.

Packs are updated separately. See [Packs](/docs/packs/overview/).

## What the updater checks

An update could be an attack, so the updater trusts nothing that it downloads. If one check fails, it refuses the update, and your version stays as it is.

:::facts

- **Signature** It must match a key that is built into the app you already have
- **Version** It must be newer than yours
- **Channel** A preview release cannot arrive as a normal one

:::

This key belongs to Rawbyte alone. Windows and macOS do not know it, or the new file, so a new version can bring back the [messages that they show](/docs/start/verify-a-download/#why-you-check-it-yourself). If you download a new version by hand, verify it again.

The check for a new version sends no project data. It does show your IP address to the server that hosts the release, like any download. [Settings](/docs/reference/settings/) has the options, and the [privacy policy](/privacy/) lists all connections.

## Go back to an older version

The updater and the Windows installer refuse older versions, because attackers use them to bring back fixed weaknesses. If a new version blocks your work, please [report it](https://github.com/BankkRoll/RawByte/issues).

To use an older version anyway:

1. Uninstall Rawbyte and keep your data.
2. Install the older version by hand.
3. Open the backup of a project that was made before the update.

## When an update fails

| What you see                   | What to do                                                                                                                                                                |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| No new version is found        | Compare your version with the [release page](https://github.com/BankkRoll/RawByte/releases). A company proxy may block the check                                          |
| The signature is not valid     | Do not install the file. Download it from the release page and [verify it](/docs/start/verify-a-download/). If that fails, [report it privately](/docs/project/security/) |
| The version is older           | Nothing. You already have a newer version                                                                                                                                 |
| Windows blocks the new version | Smart App Control may be on. See [Install on Windows](/docs/start/install-windows/#if-smart-app-control-blocks-rawbyte)                                                   |
| The installation stops halfway | On Windows, run the installer from the release page again. It repairs the app and keeps your data. On other systems, install the new version by hand                      |
