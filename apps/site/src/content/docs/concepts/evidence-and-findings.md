---
title: Evidence and findings
description: How a suspicion becomes a confirmed finding in Rawbyte, what counts as proof, and why a tool result is only a lead.
section: Concepts
order: 4
nav: Evidence
---

Every automatic result in Rawbyte is a **lead**. Only a repeated proof, accepted by a person, makes it a confirmed finding.

A scanner that reports a hundred maybes costs more time than it saves, and an AI model can describe a convincing problem that does not exist. Rawbyte treats both the same way. [Findings and reports](/docs/workbench/findings/) shows how to work with them.

## The five states

:::diagram findings

Each step needs its own proof.

:::

| State      | Meaning                                         | What moves it on             |
| ---------- | ----------------------------------------------- | ---------------------------- |
| Lead       | Something looks wrong                           | A test that shows the effect |
| Reproduced | The effect was shown again from a clean session | A review                     |
| Challenged | Somebody tries to disprove it                   | It holds                     |
| Confirmed  | The proof holds, and a person accepted it       | Your decision to report      |
| Reported   | It was handed over                              | A later retest               |

Each change of state records who made it and why. A tool or an agent cannot confirm a finding.

## What counts as proof

::::steps

### An effect

One test account read data that belongs to another. "The server answered 200" is not an effect.

### A control

The same request without the trick did not have the effect.

### A repeat

It works again with a new session and a new connection, and nothing from before.

::::

A `200` status with an empty list is not a leak. A database error is a hint, not proof of SQL injection. Each check in a [pack](/docs/packs/overview/) states its required proof and its common false positives.

## Why the session must be clean

A result can depend on something that you did earlier: a cookie, a cached page, a role that you changed. If the finding needs a preparation, such as an order that exists, it belongs in the saved steps.

## Do as little harm as possible

| Instead of                      | Use                               |
| ------------------------------- | --------------------------------- |
| A script that steals a cookie   | A script that shows a marker      |
| A command that changes a server | A computed value                  |
| A dump of a table               | A true and false comparison       |
| Another customer's record       | A second test account of your own |

## What evidence is

Evidence is a fixed copy with a content hash. It can be a request with its response, a screenshot, a line of code or a callback event. Rawbyte checks the hash when you open or export it, so a later change is visible.

## Who reviews it

A second pair of eyes is best: a colleague, or another model that tries to disprove the claim.

If you work alone, you can confirm your own finding after a clean replay. It is then marked as **self-reviewed**, on the screen and in every report, so that a reader knows how it was checked.

## Reports

A finding holds the claim, the impact, the conditions, the affected assets, the severity and a suggested fix. Exports replace known secrets.

Rawbyte does not submit reports for you. You read them and send them yourself.
