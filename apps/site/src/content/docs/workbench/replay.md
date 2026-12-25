---
title: Replay
description: Edit and resend a request, keep every version with its answer, compare results, and send groups of requests.
section: Workbench
order: 1
group: Test by hand
---

Replay is the place to change one request, send it again, and see what changed in the answer.

## Send your first request

1. Select a request in Traffic and press `Ctrl+R`, or `Cmd+R` on macOS. You can also choose **New request** and write one.
2. Change something, such as a number in the path.
3. Press `Ctrl+Enter`, or `Cmd+Enter`, to send it.

The bar above the response shows the status, size and duration, and how it differs from the version before.

Above the request you choose the protocol, target, identity, redirects and the connection. The target, the `Host` header and the name for TLS can differ, which some tests need. The gate always checks the real target.

## Go back and try another way

Every send becomes a version. Nothing is overwritten, so you can always show which request caused which answer.

- Open an earlier version and send it again to start a branch.
- Give important versions a name, such as `without token`.
- Restore a version to continue from it.

## Compare two answers

Select two versions and choose **Compare versions**. You can compare status, headers, text, bytes, structure and time. Ignore fields that always change, such as a date. Rawbyte keeps that choice for the tab.

For access tests, the content decides. Two pages of the same length can show different people.

## Use variables

Requests can contain values from the environment, an identity, an earlier answer or a script:

```text template
GET /orders/{{order.id}}?q={{search | url}} HTTP/1.1
Host: api.example.com
Authorization: Bearer {{admin.token}}
```

A missing variable stops the send and names the problem. Nothing is sent with an empty value by accident. The history shows the label of a secret and never its value. See [Variables and templates](/docs/reference/variables/).

## Automatic fixes and raw mode

Replay can keep a request valid, for example by updating the content length. You see each fix and can switch it off separately.

Raw mode applies none. It sends exactly what you typed, including broken syntax, which is how you test the way a server parses requests. This can upset servers and proxies between you and the target, so start with a lab.

## Send several requests

Put requests into a group and choose **Send group**:

| Order               | Use it to                               |
| ------------------- | --------------------------------------- |
| In sequence         | Repeat steps that depend on each other  |
| In parallel         | Look for races                          |
| Over one connection | Test how a server treats one connection |

You see the order and the number of requests before anything is sent. All of them count against the rate and the budget of the scope. Conversations over WebSocket and gRPC can be repeated with their direction and timing.

## Copy a request

Copy it as cURL, Python, JavaScript, Go or a pack test. Secrets stay labels in the copy unless you choose to reveal them.

## When something goes wrong

| What you see                           | What to do                                                                  |
| -------------------------------------- | --------------------------------------------------------------------------- |
| **Blocked by scope**                   | The message names the rule. The target may have changed with a redirect     |
| The connection failed                  | Your request is kept. The message says whether any bytes reached the target |
| The server does not accept the request | Look at raw mode and the fixes. A wrong content length is a common cause    |
| The answer is a login page             | The session of the identity expired. Choose **Refresh session**             |

If you find something, choose **Save as evidence** or press `Ctrl+E`. Then go on in [Findings](/docs/workbench/findings/).
