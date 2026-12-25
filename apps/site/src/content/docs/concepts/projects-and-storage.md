---
title: Projects and storage
description: What a Rawbyte project contains, how it is stored on your disk, how cleanup, backups and encryption work, and how to share it.
section: Concepts
order: 5
nav: Projects and storage
---

This page explains what a project is, where its data lives and what happens when you clean up, copy or delete it.

## One project for one engagement

A project holds the scope, traffic, identities, notes and findings of one piece of work. Keep clients and programs in separate projects. The scope then cannot get mixed up, and you can delete everything when the work ends.

## A folder on your disk

A project is an ordinary folder. Nothing is uploaded. New projects are in the folder `Rawbyte` in your home folder.

They are not in **Documents** on purpose. Windows and macOS often copy that folder to a cloud service, and a project holds passwords and sessions, often of other people.

It holds a database, a folder with large message bodies, and folders for snapshots and backups. [Project format](/docs/reference/project-format/) describes each file.

Bodies are compressed and stored once. If a thousand responses are identical, the project keeps one copy. Every body is named by its hash, so damage can be detected.

## Exact bytes

Rawbyte stores what was on the wire, including broken syntax and unusual line endings. A very large body can be stored in part, and it is then marked as incomplete, so that a cut body never looks complete.

## Search

Text search covers the start of each decoded body, up to 1 MiB. A regular expression on bodies has to read each candidate body and is slower.

## Snapshots, backups and undo

| Tool     | Use it for                                        |
| -------- | ------------------------------------------------- |
| Undo     | Taking back a recent change, such as a tag        |
| Snapshot | A point inside the project that you can return to |
| Backup   | A complete copy in another place                  |

A snapshot lies inside the project folder. If the disk fails, it is gone too. Only a backup on another disk helps then.

## Cleanup

Cleanup removes old traffic by query, age, number or size. It always shows first what it would remove. Pinned evidence is never removed.

## Encryption

You can encrypt a project with its bodies, search index, snapshots and backups. It can have up to three keys, and any one of them opens it:

| Key           | Where it is                      | Good for                             |
| ------------- | -------------------------------- | ------------------------------------ |
| This computer | In the keychain of your system   | Opening the project without a prompt |
| Passphrase    | In your head or password manager | Another computer                     |
| Recovery key  | On paper. Rawbyte shows it once  | The day when the others are gone     |

> [!WARNING]
> If all keys are lost, nobody can open the project, and neither can we. A backup of an encrypted project needs the same keys. Write down the recovery key and keep it apart from the computer.

**Settings**, then **Privacy**, can also lock Rawbyte after a time without activity.

Encryption protects a copied folder or a stolen laptop. It does not protect against a program that runs as you while the project is open. The number, sizes and dates of the files stay visible.

## Share a project

Export a **bundle** to give a project to somebody else. It is one file, and Rawbyte can remove known secrets from the copy. Look through it before you send it.

If you receive a bundle, Rawbyte treats it as untrusted. Its scripts stay off until you have reviewed them, and it brings no permission with it: the scope starts empty until you confirm one yourself.

## Deleting

Deleting a project moves it to a holding folder, from which it can be restored. Deleting it for good is a separate step, which you confirm each time. On a solid-state disk, deleted data can remain in the hardware for some time, which is one more reason for an encrypted disk.

## Limits

- One engine at a time can open a project, so two programs cannot damage it together.
- Do not keep an open project in a folder that a cloud service synchronizes. Such services can copy a database in the middle of a change.
- An older Rawbyte cannot open a project that a newer one has converted. See [Updates](/docs/start/updates/).
