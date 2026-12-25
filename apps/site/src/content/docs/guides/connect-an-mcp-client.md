---
title: Connect an MCP client
description: Let Claude Code, Codex or another MCP client work in a Rawbyte project, with its own permissions, limits and end date.
section: Guides
order: 4
---

MCP, the Model Context Protocol, lets an AI client use tools of another program. This guide connects a client such as Claude Code or Codex to an open project. The client gets the same tools as the built-in agent, limited to what you grant.

## Before you start

- Create a project with a confirmed scope.
- Remember that the client reads project data and usually sends it to its own model provider. See [AI and your data](/docs/guides/ai-privacy/).

## 1. Turn on the server

The MCP server is off by default. Open **Settings**, then **MCP**, and turn it on.

It has two kinds of connection:

| Connection                | Use it when                                                                          |
| ------------------------- | ------------------------------------------------------------------------------------ |
| Standard input and output | The client can start a local program. This is the simplest way, and it opens no port |
| Loopback with a token     | The client needs an address. It listens on your own computer only                    |

The server never listens on the network.

## 2. Pair the client

1. Add a client and give it a name that you will recognize, such as `claude-code`.
2. Choose its projects. A client sees no other ones.
3. Choose its permissions. **Read**, **write** and **send** are separate. Begin with read.
4. Set its limits and an end date.
5. Rawbyte shows the configuration for your client, with the token. Copy it into the configuration of the client.

Each client has its own token. Do not use one for two clients, or you cannot tell them apart and cannot revoke only one.

## 3. Try it

Restart the client and ask it something that only reads:

> Use Rawbyte to show me the scope of the current project.

The client calls `project_status`. You see the call in Rawbyte at the same moment, with the name of the client.

Then try a request, for example with this instruction:

> Draft a request for /api/notes/1 on the lab, and send it.

With the grant to send and the mode **Ask**, the confirmation appears in the Rawbyte window and not in the client. That is on purpose: a program cannot approve its own actions. The client gets the result when it repeats the call, or when it waits with `confirmation_wait`. A repeat never asks you twice.

## What a client may ask for

A client has the same abilities as the built-in agent, within your grant. It may also ask to change the scope or a limit, to see a secret, or to delete something for good. You then confirm each case in Rawbyte, in a window of the system, and there is no "allow all" for a change of scope, limits or permissions, or for deletion. [Permissions and approvals](/docs/concepts/permissions-and-approvals/) has the table.

A client can never answer a confirmation or submit a report. A tool that you did not grant is missing from its list. [Agent and MCP tools](/docs/reference/agent-tools/) lists all of them.

Keep Rawbyte open while a client works. If it is closed, a call that needs you is refused at once.

## Watch and revoke

**Settings**, then **MCP**, shows each client and what it does. **Revoke** closes its session and cancels its jobs at once.

Remove clients that you no longer use. The end date does it for you if you forget.

## Stay safe

- Text from a target can contain instructions for the model. Rawbyte marks such text as untrusted, but the client decides what its model does with it. The scope and the approvals protect you in either case.
- Other tools in the same client are outside Rawbyte's control. If the client may also read your mail or push code, a trick on a target's page could aim at those. Use a client profile with few other tools for testing. Do not send the client's own commands through the proxy, because they would count as [your browsing](/docs/concepts/scope-and-gate/#your-own-browsing).

## When something goes wrong

| What you see                           | What to do                                                                                                    |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| The client lists no tools              | Restart the client after you change its configuration. Check that the server is on and that a project is open |
| A tool is missing                      | It was not granted to this client                                                                             |
| The token is refused                   | The client was revoked or its end date has passed. Pair it again                                              |
| `approval_required`                    | A person has to decide. If Rawbyte is not open, open it and let the client repeat the call                    |
| `out_of_scope`                         | The target is not in the scope. The client can ask for a change, and you confirm it                           |
| A connection from a browser is refused | Websites may not use the server. This is a protection                                                         |
