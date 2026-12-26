---
title: What Rawbyte is
description: What Rawbyte is for, who uses it, the ideas behind it, and how a test runs from the confirmed scope to the finished report.
section: Start
order: 1
---

Rawbyte is a free, open-source desktop workbench for authorized security testing of web apps, APIs and the systems around them. It runs on Windows, macOS and Linux, needs no account, and keeps your work on your own computer.

A security test usually needs a proxy, a request editor, a fuzzer, a scanner, test accounts and a place for notes. Rawbyte holds these in one project. A request, the account that sent it and the finding it proves stay linked.

## Who it is for

:::facts

- **Security testers** Work by hand, with exact bytes, a query language and evidence they can defend
- **Developers** Check their own app, repeat a reported problem and confirm a fix
- **People who work with an AI agent** Set limits that the agent cannot talk its way around

:::

AI is optional. Every feature works completely without it.

## How a test runs

::::steps

### Set the scope

Create a [project](/docs/workbench/projects/) and confirm its targets, exclusions, limits and end date in [Scope](/docs/workbench/scope/).

### Capture

Record traffic from the test browser, a phone, a terminal or another program with the [proxy](/docs/workbench/proxy-and-intercept/).

### Explore

Search the history, resend requests in [Replay](/docs/workbench/replay/) and compare the answers.

### Compare accounts

Add test accounts. The [access matrix](/docs/workbench/access-matrix/) shows what each one can reach.

### Go wider

Fuzz, scan, or let an agent work inside a plan that you approved.

### Prove and report

Pin evidence, reproduce the result and export a report without secrets.

::::

[Your first test](/docs/start/first-test/) goes through these steps on a practice app that runs on your own machine.

## The ideas behind it

### Scope is enforced by code

You confirm which targets you may test. One component, the gate, is the only part that may open network connections to a target, and it checks each one against your rules. An instruction in a prompt is not a control. [Scope and the gate](/docs/concepts/scope-and-gate/) explains the checks and their limits.

### A person decides what matters

Reading is separate from sending, and sending is separate from revealing a secret or deleting data. A [fixed table](/docs/concepts/permissions-and-approvals/) says what an agent may do alone. For the rest it asks you, and it can never answer for you.

### A guess is not a finding

A result starts as a lead. It becomes [confirmed](/docs/concepts/evidence-and-findings/) only after it was reproduced from a clean session and a person accepted it.

### You see the bytes

Rawbyte stores exactly what was sent and received. A decoded view stands next to the bytes, never in place of them.

### One action, one path

A button, a shortcut, a script and an agent all run the same command with the same checks. There is no side door for automation.

## What it does not do

:::facts

- **Decide whether you may test** That is [your responsibility](/docs/start/authorized-use/)
- **Replace your judgment** A scan or an agent finds leads. Access rules and business logic need somebody who understands the app
- **Submit reports** You send them yourself, after you have read them
- **Report to anyone** There is no telemetry and no server behind the app. The [privacy policy](/privacy/) lists every connection it makes

:::

## Next

- Install Rawbyte on [Windows](/docs/start/install-windows/), [macOS](/docs/start/install-macos/) or [Linux](/docs/start/install-linux/).
- Move from [Burp Suite](/docs/guides/move-from-burp/) or [Caido](/docs/guides/move-from-caido/).
- Judge the safety design first, in [Architecture and trust boundaries](/docs/concepts/architecture/).
