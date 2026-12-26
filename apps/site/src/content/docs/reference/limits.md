---
title: Limits
description: Every important default and maximum in Rawbyte, for requests, commands, queries, transforms, storage and agent runs.
section: Reference
order: 12
---

Limits protect the target from too much traffic, and your computer from hostile input. Two groups are on other pages: [commands, confirmations and rules](/docs/reference/permissions-and-commands/#limits), and [queries](/docs/reference/query-language/#limits).

:::filter limits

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

## Agent runs

| Limit                                     | Default                                          |
| ----------------------------------------- | ------------------------------------------------ |
| Specialists at work                       | 3                                                |
| Requests before the plan is checked again | 250                                              |
| Failed attempts with the same approach    | 3                                                |
| Tool calls without new evidence           | 20, then the plan is reviewed                    |
| Time                                      | 2 hours, then it asks                            |
| Money for models                          | No default. You set it before the first paid run |

## Agent tools

| Limit                              | Value |
| ---------------------------------- | ----- |
| Rows in one answer                 | 100   |
| Part of a body in one answer       | 32 KB |
| Lines of source code in one answer | 400   |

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

:::

## What applies when

:::facts

- **Your own values** You can change the first six limits for requests, and those for agent runs in **Settings**, **AI**
- **Limits of a program** If a program sets its own, the lower values apply
- **Host** Means the name, so two names on one server count separately
- **Your own browsing** Has no request limit when it goes through the proxy
- **Agents** The limits for requests to a target apply to them as well. An agent can ask you to raise one
- **More than one answer** An agent asks for the next part if it needs more. [Agent and MCP tools](/docs/reference/agent-tools/) lists the limit of each tool

:::
