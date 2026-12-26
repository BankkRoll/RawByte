---
title: Secrets and labels
description: How Rawbyte keeps passwords, tokens and keys out of screens, logs and prompts, and where that protection ends.
section: Concepts
order: 3
---

Rawbyte shows a label such as `{{admin.token}}` wherever a password, token or key would appear. The value itself is read only at the moment it is needed.

## Where the values are

They are in the keychain of your system: Windows Credential Manager, the macOS login keychain, or the Secret Service on Linux. The project folder contains only the names.

If you copy a project to another computer, you enter its secrets there again, unless you move them on purpose.

## Use a label

A label is made from the identity and the field. Write it into a request:

```text
{{admin.token}}
```

The value is put in when the request is assembled for sending, after all checks. An agent can therefore use an account without ever seeing its token.

A label also survives transforms. If you encode a secret, the preview still shows the label, because the encoded form would give the secret away. The request on the wire contains the real value. The table shows the preview:

| Template                    | Result                   |
| --------------------------- | ------------------------ |
| `Bearer {{admin.token}}`    | `Bearer {{admin.token}}` |
| `{{admin.token \| base64}}` | `{{admin.token}}`        |

## Who can see a value

:::facts

- **Lists, logs, errors and prompts** Show the label
- **Every read** Needs a reason, such as sending a request or showing the value to a person. The reason is logged. The value is not
- **You** Can reveal a value on the screen. It hides itself again after 30 seconds
- **An agent** Can ask to see a value. Rawbyte then names the kind of secret, and you decide in the app

:::

## Redaction

Secrets also come back from the target, for example when a page repeats your session cookie. Redaction searches text for the known secrets and puts labels in their place before the text goes to a log, an export or a model.

It finds a value as plain text, URL-encoded, twice encoded, escaped for JSON or HTML, as hexadecimal, as Base64 at any position, and in changed case.

## What redaction misses

:::facts

- **Unknown secrets** It searches for stored values. It does not guess
- **Values shorter than four bytes** They would match everywhere, so they are listed as unprotected
- **Hidden copies** Encrypted ones, and those inside unusual compression
- **UTF-16** Text in this encoding
- **Split values** One that arrives in two pieces, when the pieces are checked one by one

:::

## Captured traffic is not redacted

The project keeps the exact bytes of requests and responses, because evidence must be exact. Raw traffic therefore contains live secrets.

> [!WARNING]
> Treat a project folder like a password file. Turn on project encryption or use an encrypted disk, and delete projects when the work ends.

## Memory

Values are cleared from memory after use. That lowers the risk of a leftover copy. It does not protect against another program with the right to read Rawbyte's memory, or against an administrator of the computer.
