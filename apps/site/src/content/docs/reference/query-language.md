---
title: Query language
description: Every form of the Rawbyte query language, with tested examples, precedence rules, corrections and limits.
section: Reference
order: 1
---

One query language works in Traffic, Map, Findings, Rules, Scanner, Coverage, the command line and MCP. This page describes its complete syntax. The query bar completes field names while you type. [Query fields](/docs/reference/query-fields/) lists every field.

## The forms

| Need               | Query                                 | Notes                                                           |
| ------------------ | ------------------------------------- | --------------------------------------------------------------- |
| Exact value        | `method:POST`                         | The whole value has to match                                    |
| Contains           | `path~admin`                          | Text fields only                                                |
| Regular expression | `body=/token_[a-z0-9]+/i`             | Text fields only                                                |
| Compare            | `status>=400`                         | Also `>`, `<` and `<=`, for numbers, sizes, durations and times |
| Range              | `size:1000..5000`                     | Both ends are included                                          |
| Open range         | `size:1mb..`                          | Or `..1mb`                                                      |
| Status class       | `status:5xx`                          | The same as `status:500..599`                                   |
| List               | `method:(PUT,PATCH,DELETE)`           | One of them has to match                                        |
| Exists             | `has:comment`                         | The field has a value                                           |
| Not                | `-type:image`                         | Put the minus directly in front                                 |
| Both               | `status:200 path~api`                 | A space means `and`. You can also write `and`                   |
| Either             | `status:401 or status:403`            |                                                                 |
| Group              | `(status:401 or status:403) path~api` |                                                                 |
| Age                | `since:2h`                            | From two hours ago until now                                    |
| After a day        | `after:2026-12-25`                    | Starts when that day ends                                       |
| Two fields         | `response.size > request.size`        | Both have to be numbers, sizes, durations or times              |
| Words              | `password reset`                      | Both words appear somewhere in the indexed text                 |
| Phrase             | `"password reset"`                    | Exactly this text                                               |
| Match case         | `cs:path~Admin`                       | Works with words too: `cs:Admin`                                |
| Sort               | `sort:-time`                          | The minus means newest or largest first                         |
| Limit              | `limit:100`                           |                                                                 |

Field names and the words `and` and `or` can be written in any case.

## Order of operations

The minus binds first, then `and`, then `or`:

```text query
a b or -c d
(a b) or ((-c) d)
```

Both lines mean the same. Use parentheses when you mix `and` with `or`. They cost nothing and prevent mistakes.

`sort` and `limit` belong to the whole query. They cannot stand inside parentheses, and they do not work in Rules, which see one message at a time.

## Text

- Text ignores case, unless the term begins with `cs:`.
- `:` compares the whole value. `host:example.com` does not find `api.example.com`. Use `host~.example.com` for subdomains.
- `type:json` also finds `application/json; charset=utf-8`, because a content type is matched by its parts.
- For fields with a name and a value, you can give the name alone or both, as in the examples below.
- Quotes keep spaces, commas and parentheses together. Inside them, write `\"` for a quote and `\\` for a backslash.

| Query                     | Finds                                         |
| ------------------------- | --------------------------------------------- |
| `param:user_id`           | Requests with this parameter                  |
| `param:user_id=42`        | The parameter with exactly this value         |
| `header:"x-api-key: abc"` | A header with exactly this value              |
| `cookie~session`          | Cookies whose name or value contains the word |
| `ip:192.0.2.0/24`         | Addresses in a network                        |
| `title:"sign in"`         | Pages with exactly this title                 |

## Regular expressions

Write the expression between slashes after `=`, and escape a slash inside it as `\/`. The flags are `i` to ignore case, `m` for line starts and ends, and `s` to let a dot match line breaks.

```text query
path=/^\/api\/v[0-9]+\//
header=/^x-forwarded-/i
```

The time to match grows evenly with the length of the text, so no expression can hang the app. In return, look-around and back-references are not supported.

## Numbers, sizes and times

| Type     | Units                                                                                       | Query                          |
| -------- | ------------------------------------------------------------------------------------------- | ------------------------------ |
| Size     | `b`, `kb`, `mb`, `gb` count in 1000. `kib`, `mib`, `gib` count in 1024. No unit means bytes | `response.size>1.5mb`          |
| Duration | `ms`, `s`, `m`, `h`, `d`, `w`. A unit is required                                           | `duration>500ms`               |
| Age      | The same units                                                                              | `since:7d`                     |
| Date     | UTC, the whole day                                                                          | `time:2026-12-24..2026-12-26`  |
| Time     | UTC, unless you add an offset                                                               | `since:2026-12-25T14:30+02:00` |

## Missing values

A test on a missing value is false. A minus is always the exact opposite. So `-type:image` also keeps records that have no type at all. To leave those out, write:

```text query
has:type -type:image
```

A field with several values, such as `tag`, matches when any of them matches.

## Mistakes and corrections

An invalid query is never guessed at and run. You get the position of the mistake, an explanation and often a correction:

| Mistake                      | Correction         | Why                               |
| ---------------------------- | ------------------ | --------------------------------- |
| `statsu:200`                 | `status:200`       | Unknown field with a similar name |
| `status!=200`                | `-status:200`      | "Not" is a minus                  |
| `not type:image`             | `-type:image`      | The same                          |
| `path=/api/v1`               | `path:/api/v1`     | `=/` starts a regular expression  |
| `status:200,404`             | `status:(200,404)` | A list needs parentheses          |
| `duration>500`               | `duration>500ms`   | A duration needs a unit           |
| `host:https://example.com/a` | `host:example.com` | A host is not a URL               |
| `before:2026-12-25`          | `time<2026-12-25`  | There is no `before`              |
| `status: 200`                | `status:200`       | No space after the colon          |
| `a && b`                     | `a and b`          |                                   |

## Limits

| Limit                             | Value                     |
| --------------------------------- | ------------------------- |
| Length of a query                 | 8 KiB                     |
| Terms                             | 256                       |
| Nested parentheses or minus signs | 32                        |
| Regular expressions               | 16, each up to 1000 bytes |
| Highest `limit`                   | 100000                    |
