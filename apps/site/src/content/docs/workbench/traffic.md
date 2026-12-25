---
title: Traffic
description: Search, sort, group, tag and export recorded requests, and send them on to other tools without copying them.
section: Workbench
order: 3
---

Traffic lists every request that Rawbyte recorded or sent, with its response. Most work starts here. This page shows how to find the interesting rows and what to do with them.

## Read the table

One request with its response is an **exchange**, and each has one row. The usual columns are number, time, method, host, path, status, type, size, duration, identity, source and tags. Choose **Columns** to add or hide some.

- **Source** shows who caused the request: the browser, a program, you, a pack, a script or the agent.
- **A dot** marks an endpoint that is new since your last session.
- **Dimmed rows** are [your own browsing](/docs/concepts/scope-and-gate/#your-own-browsing) outside the scope. They show the connection, without a path or content. You can turn them off under **Settings**, then **Privacy**.

New rows never move your selection. A button shows how many arrived, and takes you to the latest. **Pause live updates** holds the table still.

## Filter

Press `/` to go to the query bar, and type:

| Query                                              | Finds                                |
| -------------------------------------------------- | ------------------------------------ |
| `host:api.example.com status:5xx`                  | Server errors of one host            |
| `method:(POST,PUT,PATCH,DELETE) scope:in`          | Requests that may change something   |
| `has:auth type:json since:2h`                      | Recent JSON traffic with credentials |
| `path~admin -status:(401,403,404)`                 | Admin paths that were not refused    |
| `response.size > request.size sort:-size limit:50` | The largest answers first            |

If you make a mistake, Rawbyte marks the exact word and suggests a correction. [Query language](/docs/reference/query-language/) has the whole syntax. If you prefer to click, the filter builder writes the same query for you.

Choose **Save view** to keep a query together with its columns.

## Reduce the noise

- **Group similar** joins nearly identical requests, so that one endpoint is one row with a count. Rawbyte tells you why requests were grouped, and you can split a group.
- **Hide** what you never need, such as images and fonts, with a query like `-type:(image,font)`.
- **Clean up** old traffic. You see first what would be removed, and pinned evidence always stays.

## Mark and collect

Select one or several rows to add a color, a tag or a comment. A change to many rows shows their number first and can be undone.

A **collection** keeps requests for later, with an order, a status and notes. Use it as a work list, or as the input for the [access matrix](/docs/workbench/access-matrix/) or a [scan](/docs/workbench/scanner/).

## Send it on

| Action               | Shortcut       | Result                            |
| -------------------- | -------------- | --------------------------------- |
| **Send to Replay**   | `Ctrl+R`       | A copy that you can edit and send |
| **Send to Fuzz**     | `Ctrl+I`       | A template for variations         |
| **Compare selected** | `Ctrl+Shift+C` | Two exchanges side by side        |
| **Save as evidence** | `Ctrl+E`       | A fixed copy for a finding        |

On macOS, use `Cmd` instead of `Ctrl`.

## Streams

WebSocket connections, server-sent events and gRPC streams have a view of their own. It lists the messages in order, with direction, size and time. The same query language works there, for example with `ws.direction`.

## Export

Choose **Export traffic** for the selected rows. You can create HAR, cURL, raw HTTP, a Postman collection or Burp XML.

> [!WARNING]
> Exact traffic contains live passwords and sessions. Export it without secrets if anyone else will read it.

The [inspector](/docs/workbench/inspector/) describes the two panes below the table.
