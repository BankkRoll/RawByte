---
title: Scripts
description: Extend a project with small JavaScript or Python programs that work on requests, tables, checks and exports in a sandbox.
section: Workbench
order: 5
group: Automate
---

A script does what no button offers: compute a signature, add a column, or change the format of an export. You write it in JavaScript or Python, and it belongs to the project.

Look first whether a [transform](/docs/reference/transforms/), a [template](/docs/reference/variables/) or a [traffic rule](/docs/workbench/rules/) already does it. They are easier to read and to share.

## Choose where it runs

| Place                               | Example                                       |
| ----------------------------------- | --------------------------------------------- |
| Before a request is sent            | Sign the body the way the app does            |
| After a response arrives            | Take a value out of an unusual format         |
| In a table                          | Show the user number from a token as a column |
| In Fuzz                             | Create values, or decide which answers match  |
| In a [flow](/docs/workbench/flows/) | One step with your own logic                  |
| In a check                          | Compare two answers in a special way          |
| In an export                        | Write a report in the format of your team     |

## Write and test it

1. Create it in the project and choose where it runs.
2. Try it on recorded traffic. This sends nothing.
3. Read the output and the errors.
4. Turn it on.

If a script fails or takes too long, Rawbyte stops it, and the message names the line. The request that waited for it is not sent half finished.

## What a script may do

A script runs in a sandbox, a closed environment. It starts without network, files or access to other programs, and it has limits for memory and time.

:::facts

- **Sending** A script asks Rawbyte to send a request. Scope, limits and the [decision table](/docs/concepts/permissions-and-approvals/#the-decision-table) apply as for every other caller
- **Secrets** A script sees labels. If it signs something, it names the key, and the engine does the calculation
- **Files** Only the ones that you choose

:::

If it needs more, it has to ask, and you see the request. If the sandbox cannot start, the script does not run.

## Scripts from others

A script that comes with an imported project is off. Read it before you turn it on, as you would read a program from the internet. The sandbox limits the damage, but a script can still falsify what you see in the project.

If you need the same script in several projects, make a [pack](/docs/guides/write-a-pack/) of it.
