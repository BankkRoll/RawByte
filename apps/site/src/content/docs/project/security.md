---
title: Security policy
description: How to report a vulnerability in Rawbyte privately, what happens next, and which limits are already known.
section: Project
order: 3
---

This page explains how to report a weakness in Rawbyte itself. For problems that you found in other systems, contact their owners.

> [!WARNING]
> Report privately at https://github.com/BankkRoll/RawByte/security/advisories/new. Do not open a public issue, and do not include real target data or working credentials.

## What to include

- the version or commit, and your system
- what an attacker needs, and what they gain
- steps to reproduce it with a test target
- whether anyone else knows about it

## What happens next

| Step                            | Goal                  |
| ------------------------------- | --------------------- |
| Confirm that the report arrived | 3 days                |
| First assessment                | 7 days                |
| Fix for a critical problem      | 14 days               |
| Fix for a serious problem       | 30 days               |
| Public advisory                 | Together with the fix |

These are goals of a small project, not guarantees. If one cannot be met, you are told why and get a new date. You are credited unless you prefer not to be.

## Most wanted

- traffic that leaves the confirmed scope, or goes on after Stop
- actions that run without the confirmation they need, or a way to answer one without a person
- secrets in logs, prompts, exports or errors
- content from a target that runs as code in the interface
- another program, website or MCP client that controls Rawbyte
- a way out of the sandbox for packs, scripts and external tools
- problems with updates, the update key or the local certificate authority

## Known limits

A program that runs as you with debugging rights, an administrator, or a compromised system can get around local protection. Raw recorded traffic contains live secrets by design. The [known limits of the gate](/docs/concepts/scope-and-gate/#known-limits) are listed separately. A local program that uses the capture listener counts as your browser, by design. Weaknesses in the practice labs are there on purpose.

## Testing Rawbyte in good faith

The project takes no action against people who test their own copy, avoid harm to others, and allow reasonable time for a fix before they publish.

## Supported versions

The latest release receives security fixes. [Update](/docs/start/updates/) to it before you report a problem, if you can.
