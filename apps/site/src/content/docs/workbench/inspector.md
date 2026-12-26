---
title: Message inspector
description: Read and edit requests and responses as text, bytes, trees or rendered pages, and act on any selected value.
section: Workbench
order: 3
group: Record
nav: Inspector
---

The inspector shows one request or response. Traffic, Replay, Fuzz and Findings all use the same one.

## Choose a view

| View     | Shows                                          | Good for                             |
| -------- | ---------------------------------------------- | ------------------------------------ |
| Pretty   | Formatted text with colors                     | Reading                              |
| Raw      | The exact characters                           | Checking what was really sent        |
| Hex      | Every byte                                     | Binary data and invisible characters |
| Tree     | The structure of JSON, XML and similar formats | Large documents                      |
| Rendered | The page as a picture of itself                | A quick look                         |

Rawbyte remembers the last useful view for each type of content.

The view never changes the stored bytes, and an edited request is a new version. If a body was too large to store completely, the inspector says so.

## Six tabs

:::facts

- **Message** The head and the body
- **Parameters** Query, form, multipart and cookies as a list
- **Authentication** The scheme, the claims of a token, when it expires, and the flags of each cookie, in plain words
- **Timing** How long each phase took
- **Connection** Address, protocol, certificate and TLS details
- **Related** Redirects, the page that caused the request, and requests to the same endpoint

:::

## Search and act on a selection

Press [[Mod+F]] to search in the message, also with a regular expression. The search covers the whole stored body, not only the part on the screen.

Select any value to use it:

| Action             | Result                          |
| ------------------ | ------------------------------- |
| **Decode**         | The value, decoded step by step |
| **Search project** | Every place where it appears    |
| **Track**          | Where it turns up later         |
| **Make variable**  | A variable for another request  |
| **Mark for Fuzz**  | A position that Fuzz varies     |
| **Copy**           | The value on the clipboard      |

## Edit a message

In Replay and Intercept you can edit as text or with a form. There are editors for JSON, XML, forms, multipart, GraphQL, protobuf, cookies, JWT and SAML. They change only the part that you edit, and keep the order, duplicates and spacing of everything else.

You can also switch a body to another format, for example from JSON to a form. A preview comes first, with a warning if the change loses information.

> [!NOTE]
> The JWT editor shows whether a signature was checked. It never calls a token valid that it could not verify.

## Look at dangerous content safely

A page from a target can contain anything. In the rendered view it has no scripts, no network and no way to reach Rawbyte. Images, PDF files and fonts are opened in the same isolated way.

A line above the page names what was turned off, and **Show raw bytes** opens the original.

## Characters that you cannot see

Turn on invisible characters to find line breaks, tabs, zero-width characters and letters that look like others. The bytes that you copy stay the same.

If a text looks broken, compare the declared character set with the one that Rawbyte detected. It shows both and repairs nothing silently.
