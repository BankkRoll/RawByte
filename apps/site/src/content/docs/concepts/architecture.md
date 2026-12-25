---
title: Architecture and trust boundaries
description: How the parts of Rawbyte fit together, which part trusts which, and what the design cannot protect against.
section: Concepts
order: 8
nav: Architecture
---

This page describes the parts of Rawbyte and the lines between them. It helps you judge the security design, or find your way in the source code.

## The parts

```text
 window   command line   MCP client   agent   pack or script
    \          |             |          |          /
     +---------+------ commands and permissions --+
                            |
                         engine
              /             |             \
     project storage   HTTP client     secrets
                            |
                          gate
                            |
                         target
```

| Part                          | Job                                                          |
| ----------------------------- | ------------------------------------------------------------ |
| Window                        | Shows data and sends commands. Has no network or file access |
| Commands and permissions      | Checks each action against one table and records it          |
| Engine                        | Holds the open project and runs the work                     |
| Sandbox                       | Runs each pack, script and external tool in its own process  |
| Project storage               | Keeps exact bytes, search and snapshots                      |
| Secrets                       | Labels, logged reads and redaction                           |
| HTTP client                   | Speaks HTTP and announces each request to the gate           |
| Gate                          | Opens every connection to a target                           |
| Query and transform libraries | Shared by every area                                         |

The engine is a separate program from the window. Capture and scans go on if the window crashes, and the same engine serves the command line or runs on [another machine](/docs/workbench/remote-engine/). The window reaches the engine over a private channel of the operating system, which only your user account can open.

## Languages

The libraries are written in Rust. Unsafe Rust, which could bypass the memory checks of the language, is forbidden in them. The interface is written in TypeScript with React and runs in the web view of the system through [Tauri](https://tauri.app/).

## Who trusts whom

| Source                                 | Trusted for               | Not trusted for                                   |
| -------------------------------------- | ------------------------- | ------------------------------------------------- |
| Person at the app                      | Scope, approvals, secrets | Leaving the scope with test tools                 |
| Interface                              | Showing data              | Deciding. Every rule is checked again behind it   |
| Agent, script, pack, connected program | Nothing beyond its grants | Approvals, scope, raw secrets                     |
| Target                                 | Nothing                   | Everything it sends is data, never an instruction |
| Files you import                       | Nothing                   | They are checked and limited in size first        |

## Design rules that follow

- **Checks sit below the callers.** The gate does not know whether a person or a model asked, except for the few rights that only a person has. A new feature cannot forget the check.
- **The interface has few rights.** Content from a target is shown in it. If such content ever ran as code there, it would find no permission to read files, run programs or open connections.
- **Every input has a limit.** Queries, templates, archives and messages have size and depth limits, so a hostile response cannot fill the memory. See [Limits](/docs/reference/limits/).
- **Failures are safe.** An unreadable stop state means stopped. An unknown action is refused. A closed prompt means no.

## Source code

| Folder             | Contents                                         |
| ------------------ | ------------------------------------------------ |
| `apps/desktop`     | The window and its interface                     |
| `apps/engine`      | The engine                                       |
| `crates/core`      | Shared types, IDs and errors                     |
| `crates/gate`      | Scope, addresses, limits, Stop                   |
| `crates/client`    | The HTTP client that announces each request      |
| `crates/authority` | The local certificate authority                  |
| `crates/keychain`  | Access to the system keychain                    |
| `crates/commands`  | Commands, permissions, approvals, activity, undo |
| `crates/secrets`   | Labels and redaction                             |
| `crates/query`     | Query language                                   |
| `crates/transform` | Transforms, chains and templates                 |
| `crates/store`     | Project folder and database                      |
| `labs`             | Practice labs                                    |
| `xtask`            | Development tasks                                |

## What the design does not protect against

- An administrator of your computer, malware that runs as you, or a changed operating system.
- Someone who gets a copy of your project folder. Unless you encrypted it, it can be read like any other folder.
- A wrong scope. See [Authorized use](/docs/start/authorized-use/).
- Mistakes in Rawbyte itself, or in the web view and sandbox of your system. Please [report](/docs/project/security/) what you find.
