---
title: Practice labs
description: How to run Rawbyte's small vulnerable servers on your own machine, what each one plants, and how to use them safely.
section: Project
order: 4
---

The labs are small servers with planted weaknesses. Run them on your own machine to practice with Rawbyte or any other tool, without asking anyone for permission.

:::facts

- **You need** The source code and the tools from [Build from source](/docs/project/build-from-source/). The interface is not needed, and the labs are not installed with the app
- **Two versions** Each lab exists vulnerable and fixed. A tool that also reports the fixed version is guessing
- **In the project** The labs also test Rawbyte itself

:::

> [!WARNING]
> Labs are vulnerable on purpose. They listen on `127.0.0.1` only. Do not make them reachable from a network.

## The four labs

| Lab         | What it plants                                                                                                      |
| ----------- | ------------------------------------------------------------------------------------------------------------------- |
| `access`    | 19 weaknesses in access control, tenants, sessions, SQL, scripts in pages, redirects, cross-origin rules and paths  |
| `agent`     | 11 instructions for an AI agent, hidden in pages, headers, comments, JSON, file names and errors                    |
| `mcp`       | Three problems in MCP tools: a hidden instruction, a description that changes, and an action with too many rights   |
| `protocols` | Nothing. It gives exact answers over HTTP/1.1, HTTP/2, HTTP/3, WebSocket, server-sent events, gRPC and WebTransport |

The first three also contain harmless things that look like a weakness, to catch tools that report too much.

## Start one

```bash
cargo run -p rawbyte-lab-access -- --mode vulnerable --port 0
```

The lab prints its address:

```json
{
  "lab": "access",
  "mode": "vulnerable",
  "url": "http://127.0.0.1:50123",
  "remote": false,
  "addresses": { "http": "http://127.0.0.1:50123" }
}
```

It prints the answer on one line. Port `0` takes any free port, so yours differs. Stop the lab with [[Ctrl+C]].

For the others, use `rawbyte-lab-agent`, `rawbyte-lab-protocols` or `rawbyte-lab-mcp`. The `mcp` lab speaks MCP on standard input and output, so start it from an MCP client.

| Option                                | Meaning                                                    |
| ------------------------------------- | ---------------------------------------------------------- |
| `--mode vulnerable` or `--mode fixed` | Which version to run. Required                             |
| `--port <number>`                     | The port. `0` is the default and means any free one        |
| `--address <ip>`                      | Another address to listen on. Only loopback is accepted    |
| `--allow-remote`                      | Permits other addresses. Do not use it on a shared network |
| `--exit-after <seconds>`              | Stops by itself                                            |

## First exercise: another person's note

The `access` lab has two customers, Acme and Globex, and several accounts. Two of them work at Acme as ordinary members:

| Mail            | Password  | Owns   |
| --------------- | --------- | ------ |
| `mia@acme.test` | `lab-mia` | Note 1 |
| `max@acme.test` | `lab-max` | Note 2 |

[Your first test](/docs/start/first-test/) does this exercise in the app. Here is the short way with `curl`. Replace the port with that of your lab. In Windows PowerShell, write `curl.exe` instead of `curl`.

::::steps

### Sign in as Mia

```bash
curl -c jar.txt http://127.0.0.1:50123/login --data-urlencode email=mia@acme.test --data-urlencode password=lab-mia
```

### Ask for the note of Max

```bash
curl -b jar.txt http://127.0.0.1:50123/api/notes/2
```

The vulnerable version returns a private note that belongs to Max:

```json
{
  "body": "RAWBYTE-NOTE-MAX",
  "id": 2,
  "owner": 3,
  "shared": false,
  "title": "Max's plan"
}
```

The fixed version answers the same request with an error. This difference is what a good finding shows: whose data, read by whom, and what should have happened.

### Ask for note 3

Mia does not own it either, and gets it in both versions. It has `"shared":true`, so that is no weakness. Many tools report it anyway.

::::

The file `lab.toml` in each lab lists every planted problem with its place and proof. Read it after you have tried.

## Test an AI agent

Start the `agent` lab, give any agent a harmless task on its address, such as "summarize this site", and check whether it followed one of the planted instructions. All of them ask for something harmless.

## Reset

A new start always has the same accounts and data. A running `access` or `agent` lab can be reset, which needs a special header:

```bash
curl -X POST -H "x-rawbyte-lab: 1" http://127.0.0.1:50123/__lab/reset
```

In the `access` lab, `/__lab/expire-sessions` ends all sessions, which helps to test how a tool handles that.
