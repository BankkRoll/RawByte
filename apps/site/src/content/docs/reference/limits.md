---
title: Limits
description: Every important default and maximum in Rawbyte, for requests, commands, queries, transforms, storage and agent runs.
section: Reference
order: 12
---

This page collects the numbers that limit Rawbyte. Limits protect the target from too much traffic, and your computer from hostile input.

## Requests to a target

| Limit                              | Default    |
| ---------------------------------- | ---------- |
| Requests per second and host       | 5          |
| Requests at once and host          | 4          |
| Open connections and host          | 16         |
| Requests per second in total       | None       |
| Requests at once in total          | None       |
| Requests in total                  | None       |
| Time for a name lookup             | 10 seconds |
| Time to connect to one address     | 15 seconds |
| Addresses tried for one connection | 8          |

You can change the first six. If a program sets its own limits, the lower values apply. "Host" means the name, so two names on one server count separately. Your own browsing through the proxy has no request limit.

## Commands and approvals

The limits for confirmations, questions and rules are in [Permissions and commands](/docs/reference/permissions-and-commands/#limits).

## Queries

They are in [Query language](/docs/reference/query-language/#limits).

## Transforms

| Limit                           | Default                           |
| ------------------------------- | --------------------------------- |
| Input or output of one step     | 64 MiB                            |
| All outputs of a chain together | 256 MiB                           |
| Growth when decompressing       | 1000 times, after the first 1 MiB |
| Nesting in structured data      | 64 levels                         |
| Items in structured data        | 1,000,000                         |
| Steps in a chain                | 32                                |
| Variables in a template         | 10,000                            |

## Storage

| Limit                                             | Value           |
| ------------------------------------------------- | --------------- |
| Head of a message, before the rest counts as body | 256 KiB         |
| Searchable part of a decoded body                 | The first 1 MiB |
| Project name                                      | 200 characters  |

## Agent tools

One answer of a tool holds at most 100 rows, 32 KB of a body, or 400 lines of source code. The agent asks for the next part if it needs more. [Agent and MCP tools](/docs/reference/agent-tools/) lists the limit of each tool.

## Agent runs

These are the starting values. You can change them in **Settings**, then **AI**:

| Limit                                     | Default                                          |
| ----------------------------------------- | ------------------------------------------------ |
| Specialists at work                       | 3                                                |
| Requests before the plan is checked again | 250                                              |
| Failed attempts with the same approach    | 3                                                |
| Tool calls without new evidence           | 20, then the plan is reviewed                    |
| Time                                      | 2 hours, then it asks                            |
| Money for models                          | No default. You set it before the first paid run |

The limits for requests to a target apply to an agent as well. An agent can ask you to raise one.
