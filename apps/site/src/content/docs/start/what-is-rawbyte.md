---
title: What Rawbyte is
description: What Rawbyte is for, who uses it, the ideas behind it, and how a test runs from the confirmed scope to the finished report.
section: Start
order: 1
---

Rawbyte is a free, open-source desktop workbench for authorized security testing of web apps, APIs and the systems around them. It runs on Windows, macOS and Linux, needs no account, and keeps your work on your own computer.

## What it is for

A security test usually needs several tools: a proxy that records traffic, an editor that resends requests, a fuzzer, a scanner, a set of test accounts and a place for notes. Rawbyte holds these in one project. A request, the account that sent it and the finding it proves stay linked.

Three groups use it:

- **Security testers** who work by hand and want exact bytes, a query language and evidence they can defend.
- **Developers** who want to check their own app, repeat a reported problem and confirm a fix.
- **People who work with an AI agent** and want limits that the agent cannot talk its way around.

AI is optional. Every feature works completely without it.

## The ideas behind it

**Scope is enforced by code.** You confirm which targets you may test. One component, called the gate, is the only part that may open network connections to a target, and it checks each one against your rules. An instruction in a prompt is not a control. [Scope and the gate](/docs/concepts/scope-and-gate/) explains the checks and their limits.

**A person decides what matters.** Reading is separate from sending, and sending is separate from revealing a secret or deleting data. A fixed table says what an agent may do alone. For the rest it asks you, and it can never answer for you. You can read it in [Permissions and approvals](/docs/concepts/permissions-and-approvals/).

**A guess is not a finding.** A result starts as a lead. It becomes confirmed only after it was reproduced from a clean session and a person accepted it. See [Evidence and findings](/docs/concepts/evidence-and-findings/).

**You see the bytes.** Rawbyte stores exactly what was sent and received. It shows a decoded view next to it, never in place of it.

**One action, one path.** A button, a shortcut, a script and an agent all run the same command with the same checks. There is no side door for automation.

## How a test runs

1. **Set the scope.** Create a [project](/docs/workbench/projects/) and confirm its targets, exclusions, limits and end date. See [Scope](/docs/workbench/scope/).
2. **Capture.** Record traffic from the test browser, a phone, a terminal or another program. See [Proxy and intercept](/docs/workbench/proxy-and-intercept/).
3. **Explore.** Search the history, resend requests in [Replay](/docs/workbench/replay/) and compare the answers.
4. **Compare accounts.** Add test accounts, and let the [access matrix](/docs/workbench/access-matrix/) show what each one can reach.
5. **Go wider.** Fuzz, scan, or let an agent work inside a plan that you approved.
6. **Prove and report.** Pin evidence, reproduce the result and export a report without secrets.

[Your first test](/docs/start/first-test/) goes through these steps on a practice app that runs on your own machine.

## What it does not do

- It does not decide whether you may test a system. That is your responsibility. See [Authorized use](/docs/start/authorized-use/).
- It does not replace your judgment. A scan or an agent finds leads. Access rules and business logic need somebody who understands the app.
- It does not submit reports. You send them yourself, after you have read them.
- It does not report to anyone. There is no telemetry and no server behind the app. The [privacy policy](/privacy/) lists every connection it makes.

## Where to go next

- Install Rawbyte on [Windows](/docs/start/install-windows/), [macOS](/docs/start/install-macos/) or [Linux](/docs/start/install-linux/).
- Moving from another tool? Read the guide for [Burp Suite](/docs/guides/move-from-burp/) or [Caido](/docs/guides/move-from-caido/).
- Want to judge the safety design first? Start with [Architecture and trust boundaries](/docs/concepts/architecture/).
