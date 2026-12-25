---
title: Query fields
description: Every field of the Rawbyte query language with its type, where it works, and whether you can sort by it.
section: Reference
order: 2
---

Write a field, an operator and a value, as in `status:200` or `path~admin`. This page lists the 50 fields. The [query language](/docs/reference/query-language/) page explains how to combine them.

## Pick an operator

What a field holds decides what you can write after it:

| The field holds                          | Operators                                                                                       |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Text, host, content type, name and value | `:`, `~`, `=/pattern/`, lists                                                                   |
| One of a fixed set                       | `:`, lists                                                                                      |
| Number, size, duration, time             | `:`, ranges, lists, `>`, `>=`, `<`, `<=`. Also a comparison with another field of the same type |
| IP address                               | `:` with an address or a network, lists                                                         |
| Present or absent                        | Only `has:`                                                                                     |

`has:` works with every field.

## All fields

The tables use the field list of the source code.

:::facts

- **Many** One record can hold several values. A test matches when any of them does
- **Sort** `sort:` accepts the field
- **Areas** Where the field works. "All" means Traffic, Map, Findings, Rules, Scanner and Coverage

:::

:::filter fields

### Target and URL

| Field    | Description                                             | Holds                               | Many | Sort | Areas                        |
| -------- | ------------------------------------------------------- | ----------------------------------- | ---- | ---- | ---------------------------- |
| `method` | Request method                                          | Text                                | No   | Yes  | All                          |
| `scheme` | URL scheme                                              | One of `http`, `https`, `ws`, `wss` | No   | Yes  | All                          |
| `host`   | Host name or address, without the port                  | Host or address                     | No   | Yes  | All                          |
| `port`   | Port of the target                                      | Number, 0 to 65535                  | No   | Yes  | All                          |
| `path`   | URL path, without the query string                      | Text                                | No   | Yes  | All                          |
| `query`  | Raw query string, without the question mark             | Text                                | No   | No   | Traffic, Rules, Scanner      |
| `param`  | Query, form or path parameter, by name or as name=value | Name and value, joined by `=`       | Yes  | No   | All                          |
| `ip`     | Address of the target, or a network such as 10.0.0.0/8  | IP address or network               | No   | Yes  | Traffic, Map, Rules, Scanner |
| `scope`  | Whether the target is in scope                          | One of `in`, `out`                  | No   | Yes  | All                          |

### Request and response together

| Field    | Description                                                    | Holds                         | Many | Sort | Areas                        |
| -------- | -------------------------------------------------------------- | ----------------------------- | ---- | ---- | ---------------------------- |
| `header` | Header of the request or response, by name or as "name: value" | Name and value, joined by `:` | Yes  | No   | Traffic, Rules, Scanner      |
| `cookie` | Cookie sent or set, by name or as name=value                   | Name and value, joined by `=` | Yes  | No   | Traffic, Rules, Scanner      |
| `body`   | Body of the request or response                                | Text                          | Yes  | No   | Traffic, Rules, Scanner      |
| `type`   | Content type of the request or response                        | Content type                  | Yes  | No   | Traffic, Map, Rules, Scanner |
| `size`   | Size of the response body, or of one stream message            | Size                          | No   | Yes  | Traffic, Rules, Scanner      |

### Only the request

| Field            | Description                                             | Holds                         | Many | Sort | Areas                        |
| ---------------- | ------------------------------------------------------- | ----------------------------- | ---- | ---- | ---------------------------- |
| `request.header` | Request header, by name or as "name: value"             | Name and value, joined by `:` | Yes  | No   | Traffic, Rules, Scanner      |
| `request.body`   | Request body                                            | Text                          | No   | No   | Traffic, Rules, Scanner      |
| `request.type`   | Content type of the request                             | Content type                  | No   | Yes  | Traffic, Map, Rules, Scanner |
| `request.size`   | Size of the request body                                | Size                          | No   | Yes  | Traffic, Rules, Scanner      |
| `auth`           | Whether the request carries credentials. Use `has:auth` | Present or absent             | No   | No   | Traffic, Map, Rules, Scanner |

### Only the response

| Field             | Description                                  | Holds                         | Many | Sort | Areas                        |
| ----------------- | -------------------------------------------- | ----------------------------- | ---- | ---- | ---------------------------- |
| `status`          | Response status                              | Number, 0 to 999              | No   | Yes  | Traffic, Map, Rules, Scanner |
| `response.header` | Response header, by name or as "name: value" | Name and value, joined by `:` | Yes  | No   | Traffic, Rules, Scanner      |
| `response.body`   | Response body                                | Text                          | No   | No   | Traffic, Rules, Scanner      |
| `response.type`   | Content type of the response                 | Content type                  | No   | Yes  | Traffic, Map, Rules, Scanner |
| `response.size`   | Size of the response body                    | Size                          | No   | Yes  | Traffic, Rules, Scanner      |
| `title`           | Title of an HTML response                    | Text                          | No   | Yes  | Traffic, Map, Rules, Scanner |
| `redirect`        | Where the response redirects to              | Text                          | No   | Yes  | Traffic, Rules, Scanner      |

### Connection and time

| Field      | Description                                              | Holds         | Many | Sort | Areas                        |
| ---------- | -------------------------------------------------------- | ------------- | ---- | ---- | ---------------------------- |
| `time`     | When the record was made                                 | Time          | No   | Yes  | All                          |
| `duration` | Time from sending the request to the end of the response | Duration      | No   | Yes  | Traffic, Rules, Scanner      |
| `count`    | How many near-identical requests the row stands for      | Number from 0 | No   | Yes  | Traffic, Map                 |
| `protocol` | Protocol of the connection                               | Text          | No   | Yes  | Traffic, Map, Rules, Scanner |
| `tls`      | TLS version. Missing on a plain connection               | Text          | No   | Yes  | Traffic, Map, Rules, Scanner |

### Who sent it

| Field      | Description                            | Holds | Many | Sort | Areas                                |
| ---------- | -------------------------------------- | ----- | ---- | ---- | ------------------------------------ |
| `source`   | Who caused the record                  | Text  | No   | Yes  | Traffic, Findings, Scanner, Coverage |
| `process`  | Program that sent the request          | Text  | No   | Yes  | Traffic, Rules                       |
| `device`   | Device that sent the request           | Text  | No   | Yes  | Traffic, Rules                       |
| `identity` | Identity that was used                 | Text  | No   | Yes  | All                                  |
| `role`     | Role of the identity                   | Text  | No   | Yes  | All                                  |
| `tenant`   | Tenant of the identity                 | Text  | No   | Yes  | All                                  |
| `run`      | Run that produced the record           | Text  | No   | Yes  | Traffic, Findings, Scanner, Coverage |
| `check`    | Pack check, such as WEB-C01            | Text  | Yes  | No   | Traffic, Findings, Scanner, Coverage |
| `rule`     | Traffic rule that changed the exchange | Text  | Yes  | No   | Traffic                              |

### Your marks and results

| Field        | Description                      | Holds                                                                  | Many | Sort | Areas                                     |
| ------------ | -------------------------------- | ---------------------------------------------------------------------- | ---- | ---- | ----------------------------------------- |
| `tag`        | Tag                              | Text                                                                   | Yes  | No   | Traffic, Map, Findings, Scanner, Coverage |
| `color`      | Color mark                       | Text                                                                   | No   | Yes  | Traffic, Map                              |
| `comment`    | Comment                          | Text                                                                   | Yes  | No   | Traffic, Map, Findings, Scanner, Coverage |
| `collection` | Collection that holds the record | Text                                                                   | Yes  | No   | Traffic                                   |
| `finding`    | State of a linked finding        | One of `lead`, `reproduced`, `challenged`, `confirmed`, `reported`     | Yes  | No   | Traffic, Map, Findings, Scanner, Coverage |
| `coverage`   | Coverage state                   | One of `not-started`, `not-applicable`, `blocked`, `tested`, `finding` | Yes  | No   | Traffic, Map, Findings, Scanner, Coverage |

### Streams and APIs

| Field               | Description                                            | Holds                     | Many | Sort | Areas                        |
| ------------------- | ------------------------------------------------------ | ------------------------- | ---- | ---- | ---------------------------- |
| `graphql.operation` | GraphQL operation name                                 | Text                      | Yes  | No   | Traffic, Map, Rules, Scanner |
| `grpc.method`       | gRPC method, as package.Service/Method                 | Text                      | No   | Yes  | Traffic, Map, Rules, Scanner |
| `ws.direction`      | Direction of a WebSocket message, seen from the client | One of `sent`, `received` | No   | Yes  | Traffic, Rules, Scanner      |
| `event`             | Name of a server-sent event                            | Text                      | No   | Yes  | Traffic, Rules, Scanner      |

:::

## Request, response or both

`header`, `body` and `type` look at both sides of an exchange. Add a prefix to choose one:

| Query                             | Looks at             |
| --------------------------------- | -------------------- |
| `body~token`                      | Request and response |
| `request.body~token`              | Only the request     |
| `response.header:"server: nginx"` | Only the response    |

## Fields that look alike

:::facts

- **`size` and `response.size`** `size` is the response body in Traffic, or one message in a stream. `response.size` is always the response body
- **`query` and `param`** `query` is the raw text after the question mark. `param` reads single parameters, also from forms and paths
- **`source` and `process`** `source` says who caused a record: `browser`, `user`, `script`, `pack`, `agent` or `mcp`. `process` names the program that sent the request
- **`identity`, `role` and `tenant`** One account, its role, and the customer it belongs to
- **`time` and `duration`** The moment of the request, and how long the answer took

:::
