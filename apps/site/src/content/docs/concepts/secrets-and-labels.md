---
title: Secrets and labels
description: How Rawbyte keeps passwords, tokens and keys out of screens, logs and prompts, and where that protection ends.
section: Concepts
order: 3
---

This page explains how Rawbyte handles passwords, tokens and keys, and which leaks it cannot prevent.

## Where secrets are kept

Passwords, tokens and keys are stored in the keychain of your system: Windows Credential Manager, the macOS login keychain, or the Secret Service on Linux. The project folder contains only the names. If you copy a project to another computer, you enter its secrets there again, unless you move them on purpose.

## Labels instead of values

A secret has a **label** made from the identity and the field:

```text
{{admin.token}}
```

Lists, logs, errors and prompts show the label. The value itself is read only at the moment it is needed, and each read needs a reason, such as sending a request or showing the value to a person. The reason is logged. The value is not. If you reveal a value on the screen, it hides itself again after 30 seconds. An agent can ask to see a value. Rawbyte then names the kind of secret, and you decide in a system window.

You can write a label into a request. The value is put in when the request is assembled for sending, after all checks. An agent can therefore use an account without ever seeing its token.

A label also survives transforms. If you encode a secret, the preview still shows the label, because the encoded form would give the secret away.

| Template                    | Result                   |
| --------------------------- | ------------------------ |
| `Bearer {{admin.token}}`    | `Bearer {{admin.token}}` |
| `{{admin.token \| base64}}` | `{{admin.token}}`        |

The table shows the preview. The request on the wire contains the real value.

## Redaction

Secrets also come back from the target, for example when a page repeats your session cookie. Redaction searches text for the known secrets and puts labels in their place before the text goes to a log, an export or a model.

It finds a value as plain text, URL-encoded, twice encoded, escaped for JSON or HTML, as hexadecimal, as Base64 at any position, and in changed case.

## What redaction misses

- Secrets that Rawbyte does not know. It searches for stored values. It does not guess.
- Values shorter than four bytes. They would match everywhere, so they are listed as unprotected.
- Encrypted copies, and copies inside unusual compression.
- Text in UTF-16.
- A value that arrives in two pieces, when the pieces are checked one by one.

## Captured traffic is not redacted

The project keeps the exact bytes of requests and responses, because evidence must be exact. Raw traffic therefore contains live secrets.

> [!WARNING]
> Treat a project folder like a password file. Turn on project encryption or use an encrypted disk, and delete projects when the work ends.

## Memory

Values are cleared from memory after use. That lowers the risk of a leftover copy, but it does not protect against another program with the right to read Rawbyte's memory, or against an administrator of the computer.
