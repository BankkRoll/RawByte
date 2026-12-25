---
title: Project format
description: The files inside a Rawbyte project folder, how to read them with common tools, and what other programs must respect.
section: Reference
order: 9
---

This page describes the project folder for people who want to read, check or back up a project with other tools. The complete specification is [FORMAT.md](https://github.com/BankkRoll/RawByte/blob/main/crates/store/FORMAT.md) in the source code.

> [!NOTE]
> The format has a number, which is in the manifest. A newer Rawbyte converts older projects and makes a backup first. An older one refuses a newer format and leaves it unchanged.

Projects are in the folder `Rawbyte` in your home folder, unless you chose another place. [Projects and storage](/docs/concepts/projects-and-storage/) explains why they are not in **Documents**.

## The folder

| Path           | Contents                                                                                    |
| -------------- | ------------------------------------------------------------------------------------------- |
| `rawbyte.json` | The manifest with the name, ID and format version                                           |
| `project.db`   | The database. While the project is open, `project.db-wal` and `project.db-shm` belong to it |
| `project.lock` | An empty file that is locked while an engine uses the project                               |
| `bodies/`      | Message bodies, each stored once                                                            |
| `temporary/`   | Unfinished files, emptied each time the project opens                                       |
| `snapshots/`   | Copies of the database from earlier moments                                                 |
| `backups/`     | Copies of the database made before a change of format                                       |

## The manifest

```json
{
  "kind": "rawbyte-project",
  "format": 1,
  "id": "prj_019b56cbd1c07d50a4a1f0b7f3f6a001",
  "name": "Client A",
  "created": 1766664000000,
  "changed": 1766664000000
}
```

Times are milliseconds since 1970 in UTC.

## Common tools are enough

| Part                                             | Technology                                          |
| ------------------------------------------------ | --------------------------------------------------- |
| Database                                         | SQLite 3.43 or later, with its built-in text search |
| Bodies                                           | zstd                                                |
| Names of bodies, evidence and the activity chain | BLAKE3 hashes                                       |

A body is stored under the hash of its uncompressed content, as `bodies/<first two digits>/<hash>.zst`. You can therefore check each file yourself.

## Messages

A message is split once, after the first blank line, into head and body. Both parts together are exactly the recorded bytes, including the original encoding. Columns such as `host` or `status` are computed for the search and never replace the bytes.

A value called `completeness` is 0 if everything was stored, 1 if a size limit cut the message, and 2 if the connection or the recording ended early.

Four columns end in `_key`: `host_key`, `method_key`, `path_key` and `response_type_key`. They hold the same text without the difference between upper and lower case, so that Rawbyte can sort and compare quickly. Use the column without `_key` for the recorded text.

`redirected_from` names the exchange whose response led to this one. That exchange may have been removed.

## How a message was carried

The column `connection` is a JSON object of at most 32,768 bytes. A missing field means that nobody recorded the fact, never "no".

| Field             | Meaning                                                                                                                                                                                |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `is_reused`       | Whether an earlier request had already used the connection                                                                                                                             |
| `timings`         | Milliseconds from the start to each step: `connected`, `secured`, `first_sent`, `last_sent`, `first_received` and `finished`                                                           |
| `tls`             | `cipher`, `key_exchange`, `protocol`, `sent_name` and `certificate`. The version has a column of its own, also called `tls`                                                            |
| `tls.certificate` | `subject`, `names`, `issuer`, `valid_from`, `valid_until`, `problems` and `accepted_by_choice`. An empty list of problems means that the certificate was checked and nothing was wrong |

A server chooses what its certificate says. Each text is therefore cut after 256 bytes, lists keep 16 entries, and control characters are replaced.

## Rules for other programs

- Close the project first, then copy the **whole** folder. Copying only `project.db` can lose the latest changes.
- Read a copy, not the original.
- Do not write to a project. Triggers in the database refuse changes to recorded messages and to the activity record.
- Do not open a project in a program that does not know its format number.
- A project never contains links to other places, and Rawbyte refuses to open one that does.

> [!WARNING]
> The folder contains live passwords and sessions. In a project without encryption, everybody who can read the folder can read them.
