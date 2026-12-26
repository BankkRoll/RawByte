---
title: Traffic rules
description: Change, map, mock, block or slow down matching traffic automatically, with a preview first and a record on every message.
section: Workbench
order: 4
group: Record
---

A traffic rule changes messages while they pass. Use one to add a header everywhere, to answer a request yourself, or to see how an app behaves on a slow line.

[Scope rules](/docs/reference/scope-rules/) are something else: they decide whether a connection may happen at all. A traffic rule can never open the scope.

## Create a rule

1. Choose **New rule**, or create one from a message that you selected.
2. Under **When**, write a condition.
3. Under **Then**, choose what happens.
4. Under **Apply to**, choose browser traffic, Replay, Fuzz, the scanner or all of them.
5. Look at the preview. It shows recent matching messages before and after.
6. Set an end time if you need the rule only today, then turn it on.

## When: the condition

A query decides which messages match:

| Query                                       | Area  | Matches                                     |
| ------------------------------------------- | ----- | ------------------------------------------- |
| `host:api.example.com method:POST`          | Rules | Every POST to one host                      |
| `path=/^\/api\/v[0-9]+\// or path~internal` | Rules | Every version of an API, and internal paths |
| `request.type:json -has:auth`               | Rules | JSON requests without credentials           |

A rule sees one message at a time. Fields about reviews or the project, such as `tag` and `finding`, do not work here, and neither do `sort` and `limit`.

## Then: the action

| Action     | Use                                                                                               |
| ---------- | ------------------------------------------------------------------------------------------------- |
| Change     | Add, remove or replace parts of a request, response or WebSocket message                          |
| Map        | Answer from a local file or folder, or send to another server in scope                            |
| Mock       | Return a fixed, scripted or recorded response                                                     |
| Block      | Drop the request, close the connection or return a chosen status                                  |
| Simulate   | Add delay, limit bandwidth, drop connections or change DNS answers                                |
| Keep fresh | Remove cache headers, or reuse the latest cookies and authorization of the same host and identity |

A mapped folder cannot lead to files outside it. A mock is marked in the history, so that you never mistake it for an answer of the server.

## Examples

| Goal                                   | What the rule does                                      |
| -------------------------------------- | ------------------------------------------------------- |
| Test a new script without deploying it | Map `/static/app.js` to a file on your computer         |
| See an error page                      | Mock the answer of one endpoint with status 500         |
| Find features that are switched off    | Replace `"beta":false` with `"beta":true` in a response |
| Avoid old pages                        | Remove cache headers for one host                       |

A changed response changes only what the browser sees. The server still has to allow the action.

## Order and conflicts

Rules run from top to bottom. Drag a rule to move it, and put related rules into a group. If two rules want to change the same thing, Rawbyte names both.

## Stay in control

:::facts

- **On every message** A changed message names the rules that changed it. Search with `rule:` to find them later
- **End time** The bottom bar shows the time left. It saves you from a forgotten rule that falsifies tests next month
- **Agents** An agent can draft a rule. Only a person turns it on

:::

## Share rules

**Export rules** saves them as a text file, and **Import rules** loads one. Imported rules are off until you have reviewed them.

## Save what passes

Rawbyte can also mirror responses to a folder on your disk, sorted by host and path, up to a size that you set.
