---
title: Agent
description: Give the built-in AI agent a task, approve its plan, follow each action, take over at any time, and read its result.
section: Workbench
order: 4
group: Automate
---

The built-in agent tests alongside you, with the same commands as you, and asks where you have to decide. This page describes the panel and a run. Read [Working with an agent](/docs/concepts/working-with-an-agent/) for how to direct one safely.

## Start

1. [Connect a model](/docs/guides/connect-ai/). It can run on your own computer.
2. Press `Ctrl+J`, or `Cmd+J` on macOS, to open the panel.
3. Choose the model and the mode beside the message box. **Ask** is the default: the agent proposes each request and waits.
4. Describe the task: the target, the question, the accounts, and what must not happen.

| Mode          | The agent                                                          |
| ------------- | ------------------------------------------------------------------ |
| Off           | Does nothing                                                       |
| Watch         | Reads your current view and suggests ideas                         |
| Ask           | Proposes each request and waits for you                            |
| Auto in scope | Works alone inside a plan that you approved, and asks for the rest |

## What a run looks like

1. It reads the scope and the rules of the program.
2. It builds or updates the [map](/docs/workbench/map/).
3. It proposes a plan with targets, tests and a request budget. You approve or change it.
4. It tests one kind of weakness at a time.
5. It saves evidence and updates the [coverage board](/docs/workbench/coverage/).
6. It gives each candidate to three separate reviewers, told to disprove it. They are models and do not see each other's votes. Two rejections drop it.
7. It reproduces what is left from a clean session.
8. It reports findings, open leads, and everything that was not tested.

## When it asks

A confirmation appears in the conversation. Rawbyte writes it from the real action:

- **Allow once** allows this action.
- **Allow all of this kind** also adds a rule. You see it in words first, with its limit and its end. The rules that apply are listed beside the message box, where you can revoke them.
- **Decline** refuses it. With a message, you tell the agent what to do instead.

Changes of the scope, limits and permissions, and deletion for good, have no "all of this kind". You confirm each one in the conversation. [Permissions and approvals](/docs/concepts/permissions-and-approvals/) has the full table.

The agent can also ask a question with choices. Your answer is information and allows nothing.

## Follow and steer

- **Action cards** show the purpose, target, identity, request, result and evidence of each step. Choose to replay a step, take it over, or undo a local change.
- **The plan** shows what is waiting, running, done or blocked. You can edit and reorder it.
- **The context list** shows what the model can see. Remove what it does not need.
- **The cost line** shows the model, tokens, spending and what is left.

You can pause, redirect or stop at any time. You can also branch a run to try another idea, without losing the first one.

## Roles

A run can use several specialists. Each has a job and a limit:

| Role        | Job                           | Limit                                                  |
| ----------- | ----------------------------- | ------------------------------------------------------ |
| Lead        | Keeps the plan and the budget | Cannot confirm its own finding                         |
| Mapper      | Collects assets and roles     | Sends no high-risk checks                              |
| Specialist  | Tests one kind of weakness    | Cannot change its task silently                        |
| Code reader | Links source code to behavior | Code that cannot be reached is not a confirmed problem |
| Reviewer    | Tries to disprove a candidate | Does not see other votes                               |
| Reproducer  | Repeats the saved steps       | Cannot change the claim to make it pass                |
| Reporter    | Writes from confirmed facts   | Cannot add impact without evidence                     |

## Methods

The agent follows written methods, one for each kind of weakness: conditions, steps, safe tests, proof, common mistakes and when to stop. They are text files that you can read, change and extend. Each action names the method behind it. The methods are just as useful for a person who works without AI.

## Limits of a run

A run stops to check in after 250 requests or two hours, and after three failed attempts with the same approach. [Limits](/docs/reference/limits/#agent-runs) lists the starting values. You set a spending limit before the first run that costs money.

## Keep a record

Export a run to show how a result came about. The export contains the plan, each action and its result, without secrets. It can be replayed without calling a model.

## When a model refuses

Some providers refuse security work even when it is authorized. Rawbyte shows the refusal and lets you stop or choose another model. It does not disguise the request.
