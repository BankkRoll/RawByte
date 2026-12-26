---
title: MCP server and client
description: How other AI clients use a Rawbyte project through MCP, what each may do, and how the agent uses outside MCP servers.
section: Workbench
order: 1
group: Connect
nav: MCP
---

MCP, the Model Context Protocol, lets an AI client use tools from another program. Rawbyte is a server for clients such as Claude Code and Codex, and a client of other servers.

## Let a client in

[Connect an MCP client](/docs/guides/connect-an-mcp-client/) has the setup, step by step. The server is off until you turn it on.

:::facts

- **Connection** Standard input and output, or a connection on your own machine that needs a token. The server does not listen on the network, and it refuses requests from websites
- **Pairing** Each client is paired separately, with its own projects, permissions, limits and end date
- **Permissions** Reading, writing and sending are separate grants
- **Control** You see what each client does and can revoke it at once

:::

## What a client can use

The tools are the same as for the built-in agent:

| Group                 | Examples                                                         | Permission        |
| --------------------- | ---------------------------------------------------------------- | ----------------- |
| Project and scope     | Read the state, explain a scope decision, ask for a scope change | Read, Write       |
| Traffic               | Search, read parts, compare, tag                                 | Read, Write       |
| Replay and Fuzz       | Draft a request, send it, plan and run a fuzz job                | Read, Write, Send |
| Identities            | List names and roles, check a login, run the matrix              | Read, Write, Send |
| Map, code, coverage   | Search nodes and source, list gaps                               | Read, Write       |
| Browser, flows, scans | Open a page, run a flow, run a check                             | Read, Write, Send |
| Callbacks, transforms | Create a marker, apply a chain                                   | Read, Write       |
| Evidence, findings    | Pin evidence, create a lead, draft an export                     | Write, Send       |

[Agent and MCP tools](/docs/reference/agent-tools/) lists every one with its input and limit. There is no tool to answer a confirmation, install a pack or submit a report.

A tool that you did not grant is missing from the client's list. That is better than refusing it later, because the model does not try to get around it.

## Confirmations

A client gets the same questions as the built-in agent. The [decision table](/docs/concepts/permissions-and-approvals/#the-decision-table) decides, not the client.

:::facts

- **Where** In the Rawbyte window, with the name of the client. You can allow it once, allow all of this kind, or decline with a message
- **Every time** A change of the scope, a limit or a permission, and deletion for good. You confirm them in Rawbyte
- **Who** Only you. The client cannot answer, and an "always allow" in the client does not count in Rawbyte
- **Minimized or closed** If Rawbyte is minimized, a notification tells you. If it is closed, the call is refused

:::

## Use other MCP servers

The built-in agent can use outside servers, such as a documentation server. Add one under **Settings**, **MCP**:

1. Approve the server by name.
2. Read its tools and their descriptions.
3. Decide what project data it may receive. The default is none.

If a tool changes its name, description or input, Rawbyte asks you again, because descriptions can contain hidden instructions.

Local servers run in the sandbox. With **local only** turned on, remote servers are blocked.

## Practice safely

The `mcp` [practice lab](/docs/project/practice-labs/) in the source code is a server with three planted problems: a hidden instruction, a description that changes, and an action with too many rights. Connect it to see how Rawbyte, or any other client, reacts.
