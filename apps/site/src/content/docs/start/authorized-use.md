---
title: Authorized use
description: What permission you need before you test a system, what Rawbyte enforces for you, and what stays your own responsibility.
section: Start
order: 2
---

Test a system only if you own it, or if its owner gave you clear permission. In many countries, testing without permission is a crime even when you cause no harm.

This page is practical guidance, not legal advice.

## What counts as permission

:::facts

- **Your own system** It runs on infrastructure whose provider allows testing
- **A contract** It names the targets, dates and methods
- **A bug bounty or disclosure program** It has published rules. Its scope and banned tests are the limits of your permission

:::

A public website is not permission. Neither is a missing login page.

## Before you test

Answer these questions, and put each answer into the project:

| Question                                                                                                   | Where it goes                   |
| ---------------------------------------------------------------------------------------------------------- | ------------------------------- |
| Which hosts, apps and accounts are in scope, and which are excluded?                                       | [Scope](/docs/workbench/scope/) |
| Which tests are banned? Denial of service, brute force and automated scanning often are                    | Scope                           |
| Is there a request limit, a required header, or a testing window?                                          | Scope                           |
| When does the permission end?                                                                              | Scope                           |
| What should you do if you reach real personal data? Usually: stop, keep only what proves it, and report it | Project notes                   |
| Who do you call if something breaks?                                                                       | Project notes                   |

## What Rawbyte can and cannot do for you

| Rawbyte                                                      | You                                                     |
| ------------------------------------------------------------ | ------------------------------------------------------- |
| Checks each target against the rules you confirmed           | Make sure the rules match your permission               |
| Refuses excluded targets, even if another rule includes them | Know who owns a target that shares a host or an address |
| Applies request limits, testing hours and an end date        | Notice when a service is suffering                      |
| Keeps a record of actions and decisions                      | Keep the permission itself, in writing                  |

> [!WARNING]
> A scope rule is your statement, not a proof. If you add a host that you may not test, Rawbyte has no way to know.

## Work safely

- Press **Stop** as soon as something looks wrong. It ends all target traffic at once.
- Use test accounts that you own, never those of other people.
- Prefer the smallest test that answers the question. One changed record proves as much as a thousand.
- Never extract real data to make a report more convincing.
- Practice on the [practice labs](/docs/project/practice-labs/) in the source code. They run on your own machine and need no permission from anyone.

## Your duty, not a license condition

The license lets you use, change and share Rawbyte freely. Permission to test is a separate duty. It comes from the law and from your agreement with the owner of the system. The [terms of service](/terms/) say the same.
