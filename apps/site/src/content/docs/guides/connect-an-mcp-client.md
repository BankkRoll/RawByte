---
title: Connect an MCP client
description: Let Claude Code, Codex or another MCP client work in a Rawbyte project, with its own permissions, limits and end date.
section: Guides
order: 4
nav: Connect MCP clients
---

MCP, the Model Context Protocol, lets an AI client use tools of another program. A client such as Claude Code or Codex can work in an open project with the same tools as the built-in agent, limited to what you grant.

:::facts

- **You need** A project with a confirmed scope
- **Your data** The client reads project data and usually sends it to its own model provider. See [AI and your data](/docs/guides/ai-privacy/)
- **While it works** Keep Rawbyte open. If it is closed, a call that needs you is refused at once

:::

::::steps

## Turn on the server

Open **Settings**, **MCP**, and turn it on. It is off by default, and it never listens on the network.

| Connection                | Use it when                                                                          |
| ------------------------- | ------------------------------------------------------------------------------------ |
| Standard input and output | The client can start a local program. This is the simplest way, and it opens no port |
| Loopback with a token     | The client needs an address. It listens on your own computer only                    |

## Pair the client

1. Add a client and give it a name that you will recognize, such as `claude-code`.
2. Choose its projects. A client sees no other ones.
3. Choose its permissions. **Read**, **write** and **send** are separate. Begin with read.
4. Set its limits and an end date.
5. Copy the configuration that Rawbyte shows, with the token, into the configuration of the client.

Each client has its own token. If two share one, you cannot tell them apart and cannot revoke only one.

## Let it read

Restart the client and ask it:

> Use Rawbyte to show me the scope of the current project.

:::result

A call of `project_status` in Rawbyte at the same moment, with the name of the client.

:::

## Let it send

Give the client the permission to send, with the mode **Ask**, and try a request:

> Draft a request for /api/notes/1 on the lab, and send it.

:::result

A confirmation in the Rawbyte window, and not in the client. A program cannot approve its own actions.

:::

The client gets the result when it repeats the call, or when it waits with `confirmation_wait`. A repeat never asks you twice.

::::

## What a client may ask for

Within your grant, a client has the same abilities as the built-in agent. A tool that you did not grant is missing from its list.

It may also ask to change the scope or a limit, to see a secret, or to delete something for good. You confirm each case in Rawbyte. There is no "allow all" for a change of scope, limits or permissions, or for deletion.

A client can never answer a confirmation or submit a report. [Permissions and approvals](/docs/concepts/permissions-and-approvals/) has the table, and [Agent and MCP tools](/docs/reference/agent-tools/) lists all tools.

## Watch and revoke

**Settings**, **MCP** shows each client and what it does. **Revoke** closes its session and cancels its jobs at once.

Remove clients that you no longer use. The end date does it for you if you forget.

## Stay safe

:::facts

- **Text from a target** It can contain instructions for the model. Rawbyte marks such text as untrusted, but the client decides what its model does with it. The scope and the approvals protect you in either case
- **Other tools in the client** They are outside Rawbyte's control. If the client may also read your mail or push code, a trick on a target's page could aim at those. For testing, use a client profile with few other tools
- **The client's own commands** Do not send them through the proxy. They would count as [your browsing](/docs/concepts/scope-and-gate/#your-own-browsing)

:::

## When something goes wrong

| What you see                           | What to do                                                                                                    |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| The client lists no tools              | Restart the client after you change its configuration. Check that the server is on and that a project is open |
| A tool is missing                      | It was not granted to this client                                                                             |
| The token is refused                   | The client was revoked or its end date has passed. Pair it again                                              |
| `approval_required`                    | A person has to decide. If Rawbyte is not open, open it and let the client repeat the call                    |
| `out_of_scope`                         | The target is not in the scope. The client can ask for a change, and you confirm it                           |
| A connection from a browser is refused | Websites may not use the server. This is a protection                                                         |
