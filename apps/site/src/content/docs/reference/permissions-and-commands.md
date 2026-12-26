---
title: Permissions and commands
description: Facts about commands in Rawbyte, including who can act, IDs, plans, approval lifetimes, error codes and repeat safety.
section: Reference
order: 6
nav: Commands
---

These are the facts that you need as an author of a script, pack or agent. What runs and what asks is in the [decision table](/docs/concepts/permissions-and-approvals/#the-decision-table).

## Error codes

The codes are stable, and the text beside them can change.

| Code                | Meaning                                                   |
| ------------------- | --------------------------------------------------------- |
| `unknown_command`   | No such command, or it was not granted to this caller     |
| `invalid_input`     | The input does not fit the command                        |
| `too_large`         | The input is over the limit                               |
| `permission_denied` | This caller may not do it                                 |
| `approval_required` | A person has to decide, and nobody can be asked now       |
| `approval_invalid`  | The answer was no, has expired, or was for another action |
| `out_of_scope`      | The target is not in the scope                            |
| `limit_reached`     | A rate, number or budget is used up                       |
| `stopped`           | Target traffic is stopped                                 |
| `cancelled`         | The caller cancelled it                                   |
| `timed_out`         | It took too long                                          |
| `not_found`         | The object does not exist, or was removed                 |
| `conflict`          | Somebody else changed the object first                    |
| `internal`          | Rawbyte failed. The local log has the cause               |

An error also has these fields:

| Field   | Values                        | Tells you                           |
| ------- | ----------------------------- | ----------------------------------- |
| `sent`  | `nothing`, `sent`, `unknown`  | Whether anything reached the target |
| `retry` | `safe`, `unsafe`, `pointless` | Whether to try again                |
| `next`  | Text, if there is any         | What to do instead                  |

Look at `retry` before a program repeats anything. After `timed_out`, the request may have arrived.

## Repeat a command safely

If a connection breaks, a caller may not know whether its command ran. It can send an **operation ID** of up to 64 characters with the command. A second call with the same ID returns the first result and does not act again. IDs are remembered for one hour.

## Limits

| Limit                              | Value                                                                                                      |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Input of a command                 | 1 MiB, unless the command sets another limit of up to 16 MiB                                               |
| Time                               | 60 seconds, unless the command sets another limit                                                          |
| Requests in a plan                 | 250, unless you choose another number                                                                      |
| Longest plan or approval for a run | 2 hours                                                                                                    |
| Open confirmations                 | 8 for each caller                                                                                          |
| New confirmations and questions    | 20 for each caller in ten minutes                                                                          |
| Refusals within ten minutes        | 3, then the caller is paused until a person lets it go on. An approval in between does not reset the count |
| Message with a refusal             | 2,000 characters                                                                                           |
| Open questions to the person       | 3 for each caller, for one hour, with up to 6 choices                                                      |
| Rule for read requests             | 250 requests, up to 30 days                                                                                |
| Rule for a change on one target    | 50 requests, until the run ends                                                                            |
| Rule for one local command         | 25 times, until the run ends                                                                               |
| Rule for exactly one action        | 10 times, until the run ends                                                                               |
| Waiting for a person in one call   | 45 seconds                                                                                                 |
| Undo history                       | 200 changes for each actor and project                                                                     |

## Who can act

| Actor        | Meaning                 |
| ------------ | ----------------------- |
| `user`       | A person in the app     |
| `script`     | A script of the project |
| `pack`       | An installed pack       |
| `agent`      | The built-in agent      |
| `mcp_client` | A connected program     |

Every command, change and record names its actor. Only `user` can answer a confirmation or a question. The others may ask for a change of scope, limits or permissions, and `user` confirms it.

## Names and IDs

A command is named `area.action` in lowercase, such as `traffic.search` or `scope.explain`. An object has an ID with a short prefix and 32 hexadecimal digits:

| Prefix | Object   |
| ------ | -------- |
| `prj`  | Project  |
| `exc`  | Exchange |
| `str`  | Stream   |
| `ast`  | Asset    |
| `idn`  | Identity |
| `rul`  | Rule     |
| `run`  | Run      |
| `evi`  | Evidence |
| `fnd`  | Finding  |
| `act`  | Action   |
| `apr`  | Approval |
| `cli`  | Client   |
