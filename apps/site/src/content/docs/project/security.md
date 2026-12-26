---
title: Security policy
description: How to report a vulnerability in Rawbyte privately, what happens next, and which limits are already known.
section: Project
order: 3
---

> [!WARNING]
> Report a weakness in Rawbyte privately at https://github.com/BankkRoll/RawByte/security/advisories/new. Do not open a public issue, and do not include real target data or working credentials.

For problems that you found in other systems, contact their owners.

## What to include

- the version or commit, and your system
- what an attacker needs, and what they gain
- steps to reproduce it with a test target
- whether anyone else knows about it

If you can, [update](/docs/start/updates/) first. The latest release receives security fixes.

## What happens next

| Step                            | Goal                  |
| ------------------------------- | --------------------- |
| Confirm that the report arrived | 3 days                |
| First assessment                | 7 days                |
| Fix for a critical problem      | 14 days               |
| Fix for a serious problem       | 30 days               |
| Public advisory                 | Together with the fix |

These are goals of a small project, not guarantees. If one cannot be met, you are told why and get a new date. You are credited unless you prefer not to be.

## Testing Rawbyte in good faith

The project takes no action against people who test their own copy, avoid harm to others, and allow reasonable time for a fix before they publish.

## Most wanted

- traffic that leaves the confirmed scope, or goes on after Stop
- actions that run without the confirmation they need, or a way to answer one without a person
- secrets in logs, prompts, exports or errors
- content from a target that runs as code in the interface
- another program, website or MCP client that controls Rawbyte
- a way out of the sandbox for packs, scripts and external tools
- problems with updates, the update key or the local certificate authority

## Known limits

:::facts

- **Your own system** A program that runs as you with debugging rights, an administrator, or a compromised system can get around local protection
- **Raw traffic** It contains live secrets by design
- **The gate** Its [known limits](/docs/concepts/scope-and-gate/#known-limits) are listed separately
- **The capture listener** A local program that uses it counts as your browser, by design
- **The practice labs** Their weaknesses are there on purpose

:::
