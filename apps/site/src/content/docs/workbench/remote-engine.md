---
title: Remote engine
description: Run the engine on your own server while you control it from the desktop, alone or as a team with roles.
section: Workbench
order: 3
group: Connect
---

The engine can run on your own server while you control it from your desktop. This page explains when that is useful and what changes. [Host a remote engine](/docs/guides/self-host-engine/) has the setup.

## When to use it

- long jobs that should go on when you close the laptop
- programs that allow tests only from a fixed address
- a lab network that your own machine cannot reach
- a team that works on one project

For everything else, the engine on your own computer is simpler and safer.

## What is different

The top bar names the engine when it is not your own computer. Everything else looks the same: the same areas, commands and shortcuts.

Traffic comes from the server and not from your computer. The scope, limits and **Stop** are therefore enforced on the server. If your connection breaks, a running job goes on within its approved plan. When you come back, the app catches up on what you missed.

Move a project between your computer and an engine at any time. Rawbyte checks each part after the copy, and asks before it moves secrets.

## The connection

Both sides prove who they are, and the connection is encrypted. You compare a short code once, when you pair them. There is no web page to log in to, because a public control panel for security tests would be a target itself.

## Work together

| Role   | May                               |
| ------ | --------------------------------- |
| Owner  | Change scope, people and settings |
| Tester | Test within the scope             |
| Viewer | Read                              |

The engine enforces the roles, not the app. The activity record names each person. An item that somebody edits is locked for the others, and conflicts are shown instead of overwritten.

## See how it is doing

**Settings**, then **Remote**, shows the connection, version, jobs, storage, address and last backup of each engine.

## Your responsibility

The server holds live secrets and exact traffic. Encrypt its disk, keep it updated, limit who can sign in, and delete projects when the work ends. The Rawbyte project does not offer a hosted engine.
