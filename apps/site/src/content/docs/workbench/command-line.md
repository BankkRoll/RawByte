---
title: Command line
description: Use Rawbyte from a terminal, a script or CI, with stable output, safe handling of secrets and the same rules as the app.
section: Workbench
order: 2
group: Connect
---

The command line runs the same commands as the app, without a window. Use it on a server, in a script, or in a build pipeline.

## What it can do

- open a project, search it and export from it
- show and test the scope
- record traffic through the proxy
- send requests, run fuzz jobs, scans and flows
- list, reproduce and export findings
- compare a scan with a baseline

It uses the same [query language](/docs/reference/query-language/) and the same names as the app. Areas that need a picture, such as the graph of the map, exist only in the app.

The built-in help lists each command with its options and examples. Manual pages and completion for PowerShell, bash, zsh and fish come with it.

## Read the output

| Format     | For                                                  |
| ---------- | ---------------------------------------------------- |
| Text       | People. Control characters from a target are removed |
| JSON       | Programs that read one result                        |
| JSON Lines | Programs that read results as they arrive            |

:::facts

- **Streams** Results go to standard output and messages to standard error
- **Exit code** Tells a script if the command worked, and if a scan found something new
- **Version** The JSON has a version number, so a new release does not break your script without notice

:::

[File formats](/docs/reference/file-formats/) lists the files that it reads and writes.

## Permissions

The command line is not a way around the rules. The scope applies, and so do limits and **Stop**.

:::facts

- **In a terminal** Rawbyte can ask you. It asks about [changes that always ask](/docs/concepts/permissions-and-approvals/#changes-that-always-ask) in the app instead
- **In a pipeline** There is nobody to ask, so an **approval policy** has to name what is allowed. Everything else is refused at once with the error `approval_required`

:::

No policy can widen the scope, raise a limit or delete data for good.

## Pass a secret

Pass it through standard input, or let Rawbyte read it from the keychain.

Never write a password or a token as an argument. Other users of the machine can see arguments, and shells keep them in a history file.

## Repeat safely

If a connection breaks, you may not know whether a request was sent. The error says so in the field `sent`, and `retry` says whether a repeat is safe. [Permissions and commands](/docs/reference/permissions-and-commands/#error-codes) lists all codes.

## In CI

[Scan in CI](/docs/guides/scan-in-ci/) shows how to prepare a scan, save a baseline and read the result.
