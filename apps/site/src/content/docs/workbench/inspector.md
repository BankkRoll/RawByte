---
title: Message inspector
description: Read and edit requests and responses as text, bytes, trees or rendered pages, and act on any selected value.
section: Workbench
order: 3
group: Record
nav: Inspector
---

The inspector shows one request or response. You meet the same viewer in Traffic, Replay, Fuzz and Findings, so what you learn here works everywhere.

## Choose a view

| View     | Shows                                          | Good for                             |
| -------- | ---------------------------------------------- | ------------------------------------ |
| Pretty   | Formatted text with colors                     | Reading                              |
| Raw      | The exact characters                           | Checking what was really sent        |
| Hex      | Every byte                                     | Binary data and invisible characters |
| Tree     | The structure of JSON, XML and similar formats | Large documents                      |
| Rendered | The page as a picture of itself                | A quick look                         |

Rawbyte remembers the last useful view for each type of content.

A pretty view is a reading aid. The stored bytes never change, and an edited request is a new version. If a body was too large to store completely, the inspector says so.

## Six tabs

- **Message:** the head and the body
- **Parameters:** query, form, multipart and cookies as a list
- **Authentication:** the scheme, the claims of a token, when it expires, and the flags of each cookie, in plain words
- **Timing:** how long each phase took
- **Connection:** address, protocol, certificate and TLS details
- **Related:** redirects, the page that caused the request, and requests to the same endpoint

## Edit a message

In Replay and Intercept you can edit as text or with a form. There are editors for JSON, XML, forms, multipart, GraphQL, protobuf, cookies, JWT and SAML. They change only the part that you edit, and keep the order, duplicates and spacing of everything else.

You can also switch a body to another format, for example from JSON to a form. Rawbyte shows a preview first and warns you if the change loses information.

> [!NOTE]
> The JWT editor shows whether a signature was checked. It never calls a token valid that it could not verify.

## Act on a selection

Select any value to:

- **Decode** it, step by step
- **Search project** for every place where it appears
- **Track** it, to see where it turns up later
- **Make variable**, to use it in another request
- **Mark for Fuzz**, to vary it
- **Copy** it

Press `Ctrl+F`, or `Cmd+F` on macOS, to search in the message, also with a regular expression. The search covers the whole stored body, not only the part on the screen.

## Look at dangerous content safely

A page from a target can contain anything. In the rendered view it has no scripts, no network and no way to reach Rawbyte. A line above it names what was turned off, and **Show raw bytes** opens the original. Images, PDF files and fonts are opened in the same isolated way.

## Characters that you cannot see

Turn on invisible characters to find line breaks, tabs, zero-width characters and letters that look like others. The bytes that you copy stay the same.

If a text looks broken, compare the declared character set with the one that Rawbyte detected. It shows both and does not repair anything silently.
