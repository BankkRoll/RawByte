---
title: Authorized use
description: What permission you need before you test a system, what Rawbyte enforces for you, and what stays your own responsibility.
section: Start
order: 2
---

Read this page before your first test on a system that is not your own. It explains what permission you need, and which part of it a tool can check. It is practical guidance, not legal advice.

## Test only what you may test

Test a system only if you own it, or if its owner gave you clear permission. In many countries, testing without permission is a crime even when you cause no harm.

Permission usually comes from one of these:

- **Your own system**, on infrastructure whose provider allows testing.
- **A contract** that names the targets, dates and methods.
- **A bug bounty or disclosure program** with published rules. Its scope and banned tests are the limits of your permission.

A public website is not permission. Neither is a missing login page.

## Questions to answer first

1. Which hosts, apps and accounts are in scope, and which are excluded?
2. Which tests are banned? Denial of service, brute force and automated scanning often are.
3. Is there a request limit, a required header, or a testing window?
4. When does the permission end?
5. What should you do if you reach real personal data? Usually: stop, keep only what proves the problem, and report it.
6. Who do you call if something breaks?

Each answer has a place in Rawbyte. Enter the targets, banned tests, limits, headers, hours and end date in [Scope](/docs/workbench/scope/), and keep the rest in the project notes.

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

- Use test accounts that you own, never those of other people.
- Prefer the smallest test that answers the question. One changed record proves as much as a thousand.
- Never extract real data to make a report more convincing.
- Press **Stop** as soon as something looks wrong. It ends all target traffic at once.
- Practice on something built for it. The [practice labs](/docs/project/practice-labs/) in the source code run on your own machine and need no permission from anyone.

## Your duty, not a license condition

The license lets you use, change and share Rawbyte freely. Having permission to test is a separate duty, which comes from the law and from your agreement with the owner of the system. The [terms of service](/terms/) say the same.
