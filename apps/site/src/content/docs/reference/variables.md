---
title: Variables and templates
description: How to put variables, defaults and transforms into a request with double braces, in which order they are looked up, and what fails.
section: Reference
order: 3
nav: Variables
---

A template is text with variables in double braces. This page describes the syntax, the lookup order and the errors.

Templates work in Replay, Fuzz, flows, traffic rules and mock responses.

## Syntax

The results use these values: `base_url` is `https://api.example.com`, `user.id` is `42`, `name` is `Ada Lovelace` and `search` is `a b&c`. The variables `admin.token` and `api.key` are secrets, and `nick` does not exist.

| Template                                          | Result                             | What it shows                        |
| ------------------------------------------------- | ---------------------------------- | ------------------------------------ |
| `{{base_url}}/users/{{user.id}}`                  | `https://api.example.com/users/42` | Variables stand anywhere in the text |
| `{{ user.id }}`                                   | `42`                               | Spaces inside the braces are allowed |
| `{{nick ?? "guest"}}`                             | `guest`                            | A default for a missing variable     |
| `{{search \| url}}`                               | `a%20b%26c`                        | A transform                          |
| `{{search \| url \| base64}}`                     | `YSUyMGIlMjZj`                     | Transforms run from left to right    |
| `{{user.id \| prefix("id-")}}`                    | `id-42`                            | A parameter by position              |
| `{{name \| replace(with = "Eve", find = "Ada")}}` | `Eve Lovelace`                     | Parameters by name                   |
| `{{name \| slice(0, 3)}}`                         | `Ada`                              | Numbers need no quotes               |
| `{{name \| hex(uppercase = true)}}`               | `416461204C6F76656C616365`         | Switches are `true` or `false`       |
| `Bearer {{admin.token}}`                          | `Bearer {{admin.token}}`           | A secret is shown as its label       |
| `{{user.id \| hmac_sha256(api.key)}}`             | `{{api.key}}`                      | So is everything made with a secret  |
| `\{{text}}`                                       | `{{text}}`                         | A backslash keeps the braces as text |

[Transforms](/docs/reference/transforms/) lists every name and parameter.

## Lookup order

The first place that has the variable wins:

1. The current step
2. The flow
3. The identity
4. The environment, a named set of values such as "staging"
5. The project
6. Generated values

If one place has the variable but refuses to give it, the search stops there. It does not silently take another value.

## Generated values

| Variable       | Value                            |
| -------------- | -------------------------------- |
| `random.uuid`  | A new random UUID at each use    |
| `time.unix`    | Seconds since 1970               |
| `time.unix_ms` | Milliseconds since 1970          |
| `time.iso`     | The time as ISO 8601 text in UTC |

All times inside one request are the same, even if building it takes a while.

## Values from callbacks and earlier answers

| Variable                 | Value                                                                                             |
| ------------------------ | ------------------------------------------------------------------------------------------------- |
| `callback.url`           | A new marker for [callbacks](/docs/workbench/callbacks/), linked to this request                  |
| `login.response.json.id` | The field `id` from the JSON answer to the step named `login` in a [flow](/docs/workbench/flows/) |

## Keys are names

Parameters that take a key accept only the name of a stored secret. This keeps keys out of saved requests and out of the screen.

## When something is wrong

A template never sends a half-filled request. It stops and names the place:

| Template                              | Result                                                                                                        |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `{{nobody.id}}`                       | variable `nobody.id` at byte 0 is missing                                                                     |
| `{{user.id \| nope}}`                 | step 1: no transform is named `nope` (at byte 12)                                                             |
| `{{user.id \| hmac_sha256("typed")}}` | step 1: `hmac_sha256`: parameter `key` must be the name of a stored secret, never the key itself (at byte 12) |
| `{{user.id \| hmac_sha256(user.id)}}` | variable `user.id` at byte 0 is used as a key and must be stored as a secret                                  |

## Text from a target is not a template

A server can answer with text such as `{{admin.token}}`, in the hope that a tool fills it in. Rawbyte reads templates only in text written by you or another allowed author. Text from a target stays text. If you open a recorded request to edit it, braces in it are escaped first.
