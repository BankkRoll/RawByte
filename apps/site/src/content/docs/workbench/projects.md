---
title: Projects
description: Create, import, back up, archive and delete projects, and see the state of each engagement on the project page.
section: Workbench
order: 1
group: Prepare
---

A project holds one piece of work: its scope, traffic, identities, notes and findings. [Projects and storage](/docs/concepts/projects-and-storage/) shows what is inside.

## Create a project

1. Choose **New project** in the command palette or on the project page.
2. Give it the name of the engagement, such as `Client A, March`.
3. Keep the suggested folder, `Rawbyte` in your home folder, or choose another one.
4. Set the [scope](/docs/workbench/scope/). Without it, no test tool can send anything.

Do not choose a folder that a cloud service synchronizes. Windows and macOS often copy **Documents** to one, so Rawbyte does not suggest it.

Use one project for each client or program. Their scopes cannot get mixed up, and you can delete everything together when the work ends.

## See where each project stands

The left side of the project page lists the projects that you opened on this computer. The right side sums up the selected one: targets, last activity, open findings, coverage gaps, size on disk, and whether it is encrypted.

A project with an expired scope opens as usual. You can read and write everything, but target traffic stays off until you renew the scope.

## Import data

Choose **Import** to add data from another tool:

| Format             | Comes from                                 |
| ------------------ | ------------------------------------------ |
| HAR                | Browser developer tools and many proxies   |
| Burp XML           | [Burp Suite](/docs/guides/move-from-burp/) |
| Postman collection | Postman and other API clients              |
| cURL               | A copied command                           |
| Raw HTTP           | A text file                                |
| Rawbyte bundle     | Another Rawbyte                            |

Rawbyte reads the file inside a sandbox and shows what it found before it adds anything. Nothing in imported data runs.

Scripts in a bundle stay off until you have reviewed them. The scope of a bundle has no effect until you confirm it yourself.

## Snapshots and backups

:::facts

- **Snapshot** A point inside the project to which you can return. Make one before a cleanup or a large scan
- **Backup** A complete copy in another place. Choose **Back up project** and store it on another disk

:::

Only a backup helps when the disk fails.

## Finish a project

1. Export the reports and close the open findings.
2. Look at the [coverage board](/docs/workbench/coverage/) for gaps that belong in the report.
3. Archive the project if you may keep the data. Delete it if you may not.

A deleted project moves to a holding folder first, and you can restore it from there. Deleting it for good is a separate step, which you confirm again.

## When something goes wrong

| What you see                   | What to do                                                       |
| ------------------------------ | ---------------------------------------------------------------- |
| The project is already open    | Another window or engine uses it. Close it there                 |
| The project has a newer format | [Update](/docs/start/updates/) Rawbyte                           |
| The folder is missing          | Connect the disk, or open the project from its new place         |
| Rawbyte recovered the project  | It was closed during a write. The message says what was restored |
