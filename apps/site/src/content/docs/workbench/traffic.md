---
title: Traffic
description: Search, sort, group, tag and export recorded requests, and send them on to other tools without copying them.
section: Workbench
order: 1
group: Record
---

Traffic lists every request that Rawbyte recorded or sent, with its response. Filter the table, select a row, and send it on.

:::figure traffic

A query at the top, matching requests in the table, and the selected request with its response below. Sample data.

:::

## Find a request

Press [[/]] and type a query:

| Query                                              | Finds                                |
| -------------------------------------------------- | ------------------------------------ |
| `host:api.example.com status:5xx`                  | Server errors of one host            |
| `method:(POST,PUT,PATCH,DELETE) scope:in`          | Requests that may change something   |
| `has:auth type:json since:2h`                      | Recent JSON traffic with credentials |
| `path~admin -status:(401,403,404)`                 | Admin paths that were not refused    |
| `response.size > request.size sort:-size limit:50` | The largest answers first            |

Rawbyte marks a mistake at the exact word and offers a correction. If you prefer to click, the filter builder writes the same query. **Save view** keeps it together with its columns.

[Query fields](/docs/reference/query-fields/) lists everything you can ask for, and [Query language](/docs/reference/query-language/) explains the syntax.

## Read the table

Each row is an **exchange**: one request with its response. **Columns** adds or hides details.

:::facts

- **Source** Who caused the request: the browser, a program, you, a pack, a script or the agent
- **Dot** The endpoint is new since your last session
- **Dimmed row** [Your own browsing](/docs/concepts/scope-and-gate/#your-own-browsing) outside the scope. It has no path or no content, and **Settings**, **Privacy** can turn it off

:::

New rows never move your selection. A button counts them and takes you to the latest. **Pause live updates** holds the table still.

## Send it on

| Action               | Keys            | Result                            |
| -------------------- | --------------- | --------------------------------- |
| **Send to Replay**   | [[Mod+R]]       | A copy that you can edit and send |
| **Send to Fuzz**     | [[Mod+I]]       | A template for variations         |
| **Compare selected** | [[Mod+Shift+C]] | Two exchanges side by side        |
| **Save as evidence** | [[Mod+E]]       | A fixed copy for a finding        |

## See what happened on the wire

**Details** shows how long each phase took, the connection and its certificate, and the program that sent the request.

:::figure details

The Details tab of one request. Sample data.

:::

**Message** shows the bytes themselves. [Message inspector](/docs/workbench/inspector/) describes its views.

## Reduce the noise

- **Group similar** turns nearly identical requests into one row with a count. Rawbyte says why they belong together, and you can split a group.
- **Hide** what you never need with a query such as `-type:(image,font)`.
- **Clean up** removes old traffic. You see first what would go, and pinned evidence always stays.

## Mark and collect

Select one or several rows to add a color, a tag or a comment. A change to many rows shows their number first, and you can undo it.

A **collection** keeps requests with an order, a status and notes. Use it as a work list, or as input for the [access matrix](/docs/workbench/access-matrix/) or a [scan](/docs/workbench/scanner/).

## Follow a stream

WebSocket connections, server-sent events and gRPC streams list their messages in order, with direction, size and time. The same queries work there:

```text query
ws.direction:received size>10kb
```

## Export

Select rows and choose **Export traffic** for HAR, cURL, raw HTTP, a Postman collection or Burp XML.

> [!WARNING]
> Exact traffic contains live passwords and sessions. Export it without secrets if anyone else will read it.
