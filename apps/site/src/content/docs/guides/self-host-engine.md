---
title: Host a remote engine
description: Run the Rawbyte engine on your own server, pair it with the desktop app, share it with a team, and keep it safe.
section: Guides
order: 8
---

The engine is the part of Rawbyte that sends, records and stores. It can run on a server of yours while you control it from the desktop app. [Remote engine](/docs/workbench/remote-engine/) explains when that is worth it.

:::facts

- **Server** Linux, managed only by you or your team
- **Program** Docker, or the engine package from the [release page](https://github.com/BankkRoll/RawByte/releases)
- **Disk** Encrypted, because projects contain live secrets
- **Permission** You may test from the address of that server

:::

::::steps

## Install the engine

Rawbyte publishes the engine as a package and as a container image, both with build provenance. [Verify](/docs/start/verify-a-download/) the file, just like the desktop app, then install it on the server.

It runs without root rights and has no web page.

## Limit access

Open only the port of the engine in the firewall, and only for the addresses from which you work. A private network, such as a VPN, is better still.

The engine accepts paired devices only, but a server that nobody else can reach is harder to attack.

## Pair

1. Add an engine under **Settings**, **Remote**, and enter its address.
2. Start the pairing on the server. The code expires quickly, and the number of attempts is limited.
3. Compare the short code on both sides. If it is the same, confirm. If it differs, cancel: somebody could be standing in between.

:::result

The name of the engine in the top bar. It is there whenever you do not work on your own computer.

:::

Both sides now remember each other and refuse any other identity.

## Move a project

Choose the project and the engine. Rawbyte copies the project, checks each part with its hash, and continues after an interruption. It asks separately before it moves secrets.

The scope is confirmed on the engine, because the traffic starts there. Check it before the first request.

::::

## Share it with a team

| Role   | May                                   |
| ------ | ------------------------------------- |
| Owner  | Change the scope, people and settings |
| Tester | Test within the scope                 |
| Viewer | Read                                  |

Each person pairs their own device, so the activity record names who did what. An item that somebody edits is locked for others, and conflicts are shown instead of overwritten.

## Look after it

- **Check** the state of the engine in the app: version, connection, jobs, storage, address and last backup.
- **Back up** projects to another encrypted place, and try to restore one.
- **Update** the engine together with the desktop app. Versions that do not fit refuse to work together, and say so.
- **Revoke** a lost device at once. This closes its connections and cancels nothing that others started.

## Stop a job

**Stop** works through the connection. If the connection is down, a running job goes on within its approved plan. Stop it before you leave if you do not want that.

In an emergency, stop the engine on the server itself.

## Remove the engine

1. Move or delete its projects.
2. Remove it in the app.
3. Delete its data on the server.

## When something goes wrong

| What you see                          | What to do                                                                                   |
| ------------------------------------- | -------------------------------------------------------------------------------------------- |
| The engine cannot be reached          | Check the address, the port, the firewall and the VPN                                        |
| The identity has changed              | The server was set up again, or somebody is in between. Do not continue until you know which |
| The versions do not fit               | Update the older side                                                                        |
| Some events are missing after a break | Wait a moment. The engine sends what you missed, in order                                    |
| Jobs stop with **Low storage**        | Clean up old traffic, or give the server a larger disk                                       |
