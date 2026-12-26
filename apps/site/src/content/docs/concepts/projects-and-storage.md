---
title: Projects and storage
description: What a Rawbyte project contains, how it is stored on your disk, how cleanup, backups and encryption work, and how to share it.
section: Concepts
order: 5
nav: Projects and storage
---

A project is an ordinary folder on your disk. It holds the scope, traffic, identities, notes and findings of one piece of work, and nothing in it is uploaded.

Keep clients and programs in separate projects. The scope then cannot get mixed up, and you can delete everything when the work ends.

## Where it is

New projects are in the folder `Rawbyte` in your home folder. They are not in **Documents** on purpose. Windows and macOS often copy that folder to a cloud service, and a project holds passwords and sessions, often of other people.

It contains a database, a folder with large message bodies, and folders for snapshots and backups. [Project format](/docs/reference/project-format/) describes each file.

## What it stores

:::facts

- **Exact bytes** What was on the wire, including broken syntax and unusual line endings
- **Large bodies** A very large one can be stored in part. It is then marked as incomplete, so that a cut body never looks complete
- **One copy** Bodies are compressed and stored once. If a thousand responses are identical, the project keeps one copy
- **A hash** Every body is named by it, so damage can be detected
- **Text search** Covers the start of each decoded body, up to 1 MiB. A regular expression on bodies has to read each candidate body and is slower

:::

## Go back or keep a copy

| Tool     | Use it for                                        |
| -------- | ------------------------------------------------- |
| Undo     | Taking back a recent change, such as a tag        |
| Snapshot | A point inside the project that you can return to |
| Backup   | A complete copy in another place                  |

A snapshot lies inside the project folder. If the disk fails, it is gone too. Only a backup on another disk helps then.

## Clean up

Cleanup removes old traffic by query, age, number or size. It always shows first what it would remove. Pinned evidence is never removed.

## Encrypt

You can encrypt a project with its bodies, search index, snapshots and backups. It can have up to three keys, and any one of them opens it:

| Key           | Where it is                      | Good for                             |
| ------------- | -------------------------------- | ------------------------------------ |
| This computer | In the keychain of your system   | Opening the project without a prompt |
| Passphrase    | In your head or password manager | Another computer                     |
| Recovery key  | On paper. Rawbyte shows it once  | The day when the others are gone     |

> [!WARNING]
> If all keys are lost, nobody can open the project, and neither can we. A backup of an encrypted project needs the same keys. Write down the recovery key and keep it apart from the computer.

Encryption protects a copied folder or a stolen laptop. It does not protect against a program that runs as you while the project is open. The number, sizes and dates of the files stay visible.

**Settings**, **Privacy** can also lock Rawbyte after a time without activity.

## Share

Export a **bundle** to give a project to somebody else. It is one file, and Rawbyte can remove known secrets from the copy. Look through it before you send it.

If you receive a bundle, Rawbyte treats it as untrusted. Its scripts stay off until you have reviewed them. It brings no permission with it: the scope starts empty until you confirm one yourself.

## Delete

Deleting a project moves it to a holding folder, from which it can be restored. Deleting it for good is a separate step, which you confirm each time.

On a solid-state disk, deleted data can remain in the hardware for some time, which is one more reason for an encrypted disk.

## Limits

:::facts

- **One engine at a time** Only one can open a project, so two programs cannot damage it together
- **Cloud folders** Do not keep an open project in a folder that a cloud service synchronizes. Such services can copy a database in the middle of a change
- **Older versions** They cannot open a project that a newer Rawbyte has converted. See [Updates](/docs/start/updates/)

:::
