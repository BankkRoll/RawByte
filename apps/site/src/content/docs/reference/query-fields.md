---
title: Query fields
description: Every field of the Rawbyte query language with its type, where it works, and whether you can sort by it.
section: Reference
order: 2
---

This page lists all fields that a query can use. The table is generated from the field list in the source code. The [query language](/docs/reference/query-language/) page explains the syntax.

## All fields

"Several values" means that one record can hold more than one, and a test matches when any of them does. "All" areas are Traffic, Map, Findings, Rules, Scanner and Coverage.

| Field               | Holds                                                                  | Several values | Sort | Areas                                     | Description                                                    |
| ------------------- | ---------------------------------------------------------------------- | -------------- | ---- | ----------------------------------------- | -------------------------------------------------------------- |
| `method`            | Text                                                                   | No             | Yes  | All                                       | Request method                                                 |
| `scheme`            | One of `http`, `https`, `ws`, `wss`                                    | No             | Yes  | All                                       | URL scheme                                                     |
| `host`              | Host or address                                                        | No             | Yes  | All                                       | Host name or address, without the port                         |
| `port`              | Number, 0 to 65535                                                     | No             | Yes  | All                                       | Port of the target                                             |
| `path`              | Text                                                                   | No             | Yes  | All                                       | URL path, without the query string                             |
| `query`             | Text                                                                   | No             | No   | Traffic, Rules, Scanner                   | Raw query string, without the question mark                    |
| `param`             | Name and value, joined by `=`                                          | Yes            | No   | All                                       | Query, form or path parameter, by name or as name=value        |
| `header`            | Name and value, joined by `:`                                          | Yes            | No   | Traffic, Rules, Scanner                   | Header of the request or response, by name or as "name: value" |
| `cookie`            | Name and value, joined by `=`                                          | Yes            | No   | Traffic, Rules, Scanner                   | Cookie sent or set, by name or as name=value                   |
| `body`              | Text                                                                   | Yes            | No   | Traffic, Rules, Scanner                   | Body of the request or response                                |
| `type`              | Content type                                                           | Yes            | No   | Traffic, Map, Rules, Scanner              | Content type of the request or response                        |
| `request.header`    | Name and value, joined by `:`                                          | Yes            | No   | Traffic, Rules, Scanner                   | Request header, by name or as "name: value"                    |
| `request.body`      | Text                                                                   | No             | No   | Traffic, Rules, Scanner                   | Request body                                                   |
| `request.type`      | Content type                                                           | No             | Yes  | Traffic, Map, Rules, Scanner              | Content type of the request                                    |
| `request.size`      | Size                                                                   | No             | Yes  | Traffic, Rules, Scanner                   | Size of the request body                                       |
| `status`            | Number, 0 to 999                                                       | No             | Yes  | Traffic, Map, Rules, Scanner              | Response status                                                |
| `response.header`   | Name and value, joined by `:`                                          | Yes            | No   | Traffic, Rules, Scanner                   | Response header, by name or as "name: value"                   |
| `response.body`     | Text                                                                   | No             | No   | Traffic, Rules, Scanner                   | Response body                                                  |
| `response.type`     | Content type                                                           | No             | Yes  | Traffic, Map, Rules, Scanner              | Content type of the response                                   |
| `response.size`     | Size                                                                   | No             | Yes  | Traffic, Rules, Scanner                   | Size of the response body                                      |
| `title`             | Text                                                                   | No             | Yes  | Traffic, Map, Rules, Scanner              | Title of an HTML response                                      |
| `redirect`          | Text                                                                   | No             | Yes  | Traffic, Rules, Scanner                   | Where the response redirects to                                |
| `size`              | Size                                                                   | No             | Yes  | Traffic, Rules, Scanner                   | Size of the response body, or of one stream message            |
| `time`              | Time                                                                   | No             | Yes  | All                                       | When the record was made                                       |
| `duration`          | Duration                                                               | No             | Yes  | Traffic, Rules, Scanner                   | Time from sending the request to the end of the response       |
| `count`             | Number from 0                                                          | No             | Yes  | Traffic, Map                              | How many near-identical requests the row stands for            |
| `protocol`          | Text                                                                   | No             | Yes  | Traffic, Map, Rules, Scanner              | Protocol of the connection                                     |
| `tls`               | Text                                                                   | No             | Yes  | Traffic, Map, Rules, Scanner              | TLS version. Missing on a plain connection                     |
| `ip`                | IP address or network                                                  | No             | Yes  | Traffic, Map, Rules, Scanner              | Address of the target, or a network such as 10.0.0.0/8         |
| `process`           | Text                                                                   | No             | Yes  | Traffic, Rules                            | Program that sent the request                                  |
| `device`            | Text                                                                   | No             | Yes  | Traffic, Rules                            | Device that sent the request                                   |
| `source`            | Text                                                                   | No             | Yes  | Traffic, Findings, Scanner, Coverage      | Who caused the record                                          |
| `identity`          | Text                                                                   | No             | Yes  | All                                       | Identity that was used                                         |
| `role`              | Text                                                                   | No             | Yes  | All                                       | Role of the identity                                           |
| `tenant`            | Text                                                                   | No             | Yes  | All                                       | Tenant of the identity                                         |
| `scope`             | One of `in`, `out`                                                     | No             | Yes  | All                                       | Whether the target is in scope                                 |
| `rule`              | Text                                                                   | Yes            | No   | Traffic                                   | Traffic rule that changed the exchange                         |
| `run`               | Text                                                                   | No             | Yes  | Traffic, Findings, Scanner, Coverage      | Run that produced the record                                   |
| `check`             | Text                                                                   | Yes            | No   | Traffic, Findings, Scanner, Coverage      | Pack check, such as WEB-C01                                    |
| `tag`               | Text                                                                   | Yes            | No   | Traffic, Map, Findings, Scanner, Coverage | Tag                                                            |
| `color`             | Text                                                                   | No             | Yes  | Traffic, Map                              | Color mark                                                     |
| `comment`           | Text                                                                   | Yes            | No   | Traffic, Map, Findings, Scanner, Coverage | Comment                                                        |
| `collection`        | Text                                                                   | Yes            | No   | Traffic                                   | Collection that holds the record                               |
| `finding`           | One of `lead`, `reproduced`, `challenged`, `confirmed`, `reported`     | Yes            | No   | Traffic, Map, Findings, Scanner, Coverage | State of a linked finding                                      |
| `coverage`          | One of `not-started`, `not-applicable`, `blocked`, `tested`, `finding` | Yes            | No   | Traffic, Map, Findings, Scanner, Coverage | Coverage state                                                 |
| `graphql.operation` | Text                                                                   | Yes            | No   | Traffic, Map, Rules, Scanner              | GraphQL operation name                                         |
| `grpc.method`       | Text                                                                   | No             | Yes  | Traffic, Map, Rules, Scanner              | gRPC method, as package.Service/Method                         |
| `ws.direction`      | One of `sent`, `received`                                              | No             | Yes  | Traffic, Rules, Scanner                   | Direction of a WebSocket message, seen from the client         |
| `event`             | Text                                                                   | No             | Yes  | Traffic, Rules, Scanner                   | Name of a server-sent event                                    |
| `auth`              | Present or absent                                                      | No             | No   | Traffic, Map, Rules, Scanner              | Whether the request carries credentials. Use `has:auth`        |

## Operators by type

| Type                                     | Accepts                                                                                         |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Text, host, content type, name and value | `:`, `~`, `=/pattern/`, lists                                                                   |
| One of a fixed set                       | `:`, lists                                                                                      |
| Number, size, duration, time             | `:`, ranges, lists, `>`, `>=`, `<`, `<=`. Also a comparison with another field of the same type |
| IP address                               | `:` with an address or a network, lists                                                         |
| Present or absent                        | Only `has:`                                                                                     |

`has:` works with every field.

## Request, response or both

`header`, `body` and `type` look at both sides of an exchange. Add a prefix to choose one:

| Query                             | Looks at             |
| --------------------------------- | -------------------- |
| `body~token`                      | Request and response |
| `request.body~token`              | Only the request     |
| `response.header:"server: nginx"` | Only the response    |

## Fields that look alike

- `size` is the response body in Traffic, or the size of one message in a stream. `response.size` is always the response body.
- `query` is the raw text after the question mark. `param` reads single parameters, also from forms and paths.
- `source` says who caused a record: `browser`, `user`, `script`, `pack`, `agent` or `mcp`. `process` names the program that sent the request.
- `identity` is one account, `role` its role, and `tenant` the customer it belongs to.
- `time` is the moment of the request. `duration` is how long the answer took.
