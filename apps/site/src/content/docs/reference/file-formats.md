---
title: File formats
description: What each file of Rawbyte is for, which ones belong in version control, and how versions, unknown fields and imports are handled.
section: Reference
order: 10
---

Everything that you create in Rawbyte can leave it again, in documented formats.

## The files

| File           | Contents                                                                              | Good for version control |
| -------------- | ------------------------------------------------------------------------------------- | ------------------------ |
| Project folder | The complete local project. See [Project format](/docs/reference/project-format/)     | No                       |
| Bundle         | One archive of a project, if you want without secrets                                 | No                       |
| Scope file     | Targets, exclusions, limits, hours and dates                                          | Yes                      |
| Rule file      | [Traffic rules](/docs/workbench/rules/) in their order                                | Yes                      |
| Flow file      | Steps, inputs, checks and cleanup of a [flow](/docs/workbench/flows/)                 | Yes                      |
| Method file    | Written test instructions for people and agents                                       | Yes                      |
| Policy file    | Choices for the [scanner](/docs/workbench/scanner/), or what may run without approval | Yes                      |
| Chain          | Steps of a transform. See [Decoder](/docs/workbench/decoder/#saved-chains)            | Yes                      |
| Pack file      | Signed checks, screens and data of a [pack](/docs/packs/overview/)                    | As a release file        |
| Evidence file  | Selected proof with its hashes                                                        | No                       |

> [!WARNING]
> Project folders, bundles with secrets and evidence files contain exact traffic. Do not put them into a repository.

## Formats of other tools

| Direction           | Formats                                 |
| ------------------- | --------------------------------------- |
| Traffic in and out  | HAR, cURL, raw HTTP, Postman, Burp XML  |
| API descriptions in | OpenAPI, GraphQL schema, `.proto` files |
| Reports out         | Markdown, HTML, PDF, SARIF, JSON        |
| Scan results out    | SARIF, JUnit, JSON, JSON Lines          |
| Map out             | JSON, GraphML, image                    |
| Bill of materials   | CycloneDX, SPDX                         |

## Rules for text files

:::facts

- **Version number** Each file names the version of its format. Rawbyte does not overwrite a file of a version that it does not know
- **Stable order** Fields are always written in the same order, so that a comparison shows only real changes
- **Unknown fields** Stay. If a newer Rawbyte added a field, an older one keeps it when it saves the file
- **No secrets** Text files contain labels, such as `{{admin.token}}`, and never the value

:::

## What a method file contains

A method describes how to test for one kind of weakness, for a person or an agent:

| Part            | Answers                               |
| --------------- | ------------------------------------- |
| Preconditions   | What do I need, such as two accounts? |
| Steps           | What do I do, in which order?         |
| Safe tests      | Which requests are harmless?          |
| Proof           | What must I see to be sure?           |
| False positives | What looks the same and is fine?      |
| Stop rules      | When do I stop at once?               |

Copy an existing method to write your own. Rawbyte checks that no part is missing, and compares two versions for you.

## Import files from others

Every file from outside is untrusted. Rawbyte checks its size and structure first, inside the sandbox. A double-click on the file starts the same checks, and a file name that looks like one of Rawbyte's does not make it safe.

| Imported                 | What happens                                                 |
| ------------------------ | ------------------------------------------------------------ |
| Rules, flows and scripts | Are off until you have reviewed them                         |
| Pack                     | Needs a valid signature and your approval of its permissions |
| Method                   | Is marked as not reviewed                                    |
| Scope file               | Is only a suggestion that you confirm entry by entry         |
