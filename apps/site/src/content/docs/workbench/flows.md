---
title: Flows
description: Record a process with several steps, such as a login or checkout, clean it up, debug it and repeat it exactly.
section: Workbench
order: 2
group: Automate
---

A flow repeats a process with several steps exactly: a login, a checkout, the setup of test data, or a check that a fixed problem stays fixed.

## Record your first flow

1. Choose **Record flow**.
2. Go through the process in the test browser, slowly and once.
3. Stop the recording. Rawbyte shows the captured actions first.
4. Remove what does not matter, such as images and statistics.
5. Look at the values. Secrets are already replaced by references. Take values that change, such as a form token, from an earlier answer.
6. Choose **Run flow** to see if it works.

A recording is a draft. The cleanup in steps 4 and 5 makes it reliable.

## Add and edit steps

Choose **Add step**. You can edit the flow as a picture or as text. Both show the same flow and stay in step, and everything works by keyboard.

| Step            | What it does                                                    |
| --------------- | --------------------------------------------------------------- |
| Request         | Sends a request                                                 |
| Extract         | Takes a value out of an answer                                  |
| Check           | Compares a value with what you expect, and fails otherwise      |
| Condition, loop | Decides what comes next. Loops have a limit                     |
| Wait            | Waits for a time or an event                                    |
| Browser action  | Clicks or types in the test browser                             |
| Transform       | Changes a value with a [transform](/docs/reference/transforms/) |
| Script          | Runs a small program with limited rights                        |
| Approval        | Asks a person before it goes on                                 |
| Flow            | Runs another flow                                               |
| Cleanup         | Runs at the end, also after a failure                           |

## Use values from earlier steps

Give a step a name, and later steps can use its answer. This request uses the answer to the step `create`:

```http
GET /api/orders/{{create.response.json.id}} HTTP/1.1
Authorization: Bearer {{identity.token}}
```

## When a step fails

For each step, you decide how often to try again, how long to wait, and what happens on failure. A step that changes something is not repeated by default, because the first try may have worked.

To find the mistake:

1. Set a breakpoint, or choose to run from one step.
2. Go on step by step. The output shows the input, result, variables and duration of each one.
3. Look at the history of a variable to see where it went wrong. Secrets appear as labels.

## Use a flow elsewhere

- as the login of an [identity](/docs/workbench/identities/)
- as the preparation of a [scan](/docs/workbench/scanner/) for one step
- as the reproduction of a [finding](/docs/workbench/findings/)
- on a schedule, or in [CI](/docs/guides/scan-in-ci/)

Each time a schedule starts, Rawbyte checks scope, permission and end date again.

## Rights

Each step keeps its own permission. A flow does not allow something that its steps would not be allowed to do alone, and a flow drafted by an agent starts turned off.

## Text files

Flows are stored as readable text in a stable order. You can review a change in Git and compare two versions step by step. A flow that was recorded on Windows runs the same way on macOS and Linux.

An imported flow is off until you have reviewed it.
