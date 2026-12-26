---
title: Agent and MCP tools
description: The tools that the built-in agent and MCP clients can use, with input, result, permission and limit, plus resources and prompts.
section: Reference
order: 11
nav: Agent tools
---

The built-in agent and paired MCP clients use the same tools. [MCP server and client](/docs/workbench/mcp/) explains how to connect a client.

## All tools

:::facts

- **Permission** Read, Write or Send, granted separately, so one client can read and another one send. A tool that you did not grant is missing from the list of the client
- **Limit** What the tool cannot do, or how much one answer holds
- **Plans** Tools that plan something, such as `fuzz_plan`, send nothing. The tool that runs the plan needs the permission to send, and the [decision table](/docs/concepts/permissions-and-approvals/#the-decision-table) applies

:::

:::filter tools

### Project and scope

| Tool              | Input               | Returns                           | Permission | Limit                     |
| ----------------- | ------------------- | --------------------------------- | ---------- | ------------------------- |
| `project_status`  | None                | Name, scope state, counts, health | Read       | Current project only      |
| `scope_explain`   | Target              | Decision, rule and limits         | Read       | Sends nothing             |
| `scope_propose`   | Targets, reason     | The person's decision             | Write      | Changes only if confirmed |
| `activity_search` | Actor, action, time | Matching records                  | Read       | Secrets removed           |

### Traffic

| Tool               | Input                        | Returns                          | Permission | Limit               |
| ------------------ | ---------------------------- | -------------------------------- | ---------- | ------------------- |
| `traffic_search`   | Query, sort, cursor          | Compact exchange rows            | Read       | 100 rows per page   |
| `traffic_get`      | Exchange ID, parts           | Selected headers or body         | Read       | 32 KB per body page |
| `traffic_compare`  | Exchange IDs, ignored fields | Structured differences           | Read       | Up to 10 items      |
| `traffic_related`  | Exchange ID                  | Origin, redirects, same endpoint | Read       | 100 links           |
| `traffic_annotate` | IDs, tag, note               | Updated items                    | Write      | Undo available      |
| `rule_preview`     | Matcher, actions, sample     | Before and after                 | Read       | Uses stored traffic |
| `rule_create`      | Rule, places, expiry         | Disabled rule                    | Write      | A person enables it |

### Replay and Fuzz

| Tool            | Input                            | Returns                  | Permission | Limit                |
| --------------- | -------------------------------- | ------------------------ | ---------- | -------------------- |
| `request_draft` | Source or raw data, changes      | Draft and scope decision | Write      | Sends nothing        |
| `request_send`  | Draft, identity                  | Exchange summary         | Send       | One request          |
| `request_group` | Drafts, order                    | Results by request       | Send       | Plan limit applies   |
| `fuzz_plan`     | Draft, positions, values, limits | Preview and count        | Write      | Sends nothing        |
| `fuzz_run`      | Approved plan                    | Job ID                   | Send       | Fixed count and rate |
| `job_status`    | Job ID, cursor                   | Progress and new results | Read       | No fast polling      |
| `job_control`   | Job ID, pause, resume or stop    | New state                | Write      | Stop always allowed  |

### Identity and access

| Tool               | Input                    | Returns                    | Permission | Limit                 |
| ------------------ | ------------------------ | -------------------------- | ---------- | --------------------- |
| `identity_list`    | None                     | Names, roles and state     | Read       | Never returns secrets |
| `identity_check`   | Identity                 | Working, expired or failed | Send       | One login check       |
| `matrix_plan`      | Exchanges, identities    | Expected cells and risks   | Write      | Sends nothing         |
| `matrix_run`       | Approved plan            | Mismatch summary           | Send       | Writes ask separately |
| `object_owner_set` | Object, identity, source | Ownership record           | Write      | Undo available        |

### Map, code and coverage

| Tool              | Input                           | Returns                   | Permission | Limit                 |
| ----------------- | ------------------------------- | ------------------------- | ---------- | --------------------- |
| `map_search`      | Text, type, relation            | Matching nodes            | Read       | 100 nodes             |
| `map_node`        | Node ID                         | Evidence, tests and links | Read       | No large bodies       |
| `map_add`         | Asset, relation, source         | Labeled node              | Write      | Marked as agent-added |
| `code_search`     | Query, path                     | Matching lines            | Read       | Project source only   |
| `code_read`       | File, line range                | Source text               | Read       | 400 lines             |
| `code_trace`      | Input or function               | Possible paths            | Read       | Marks uncertain links |
| `coverage_gaps`   | Assets, classes                 | Untested or blocked items | Read       | Prioritized           |
| `coverage_update` | Cell, state, evidence or reason | Updated cell              | Write      | Evidence required     |

### Browser

| Tool                 | Input                | Returns                  | Permission | Limit                       |
| -------------------- | -------------------- | ------------------------ | ---------- | --------------------------- |
| `browser_open`       | URL, identity        | Page state               | Send       | Isolated profile            |
| `browser_snapshot`   | Page                 | Structure and safe text  | Read       | Marked untrusted            |
| `browser_action`     | Page, action, target | Changes and requests     | Send       | State changes may ask       |
| `browser_trace`      | Page, input          | Source-to-function paths | Send       | Harmless marker             |
| `browser_screenshot` | Page or element      | Evidence image           | Read       | Personal data can be hidden |

### Flows and scans

| Tool         | Input                       | Returns                          | Permission | Limit                          |
| ------------ | --------------------------- | -------------------------------- | ---------- | ------------------------------ |
| `flow_read`  | Flow ID                     | Steps, inputs and checks         | Read       | Secrets as labels              |
| `flow_draft` | Steps or recording          | Disabled Flow                    | Write      | Validated                      |
| `flow_run`   | Flow, inputs, identity      | Job ID                           | Send       | Each step keeps its permission |
| `scan_plan`  | Targets, policy, identities | Checks, count and risk           | Write      | Sends nothing                  |
| `scan_run`   | Approved plan               | Job ID                           | Send       | Budget enforced                |
| `check_run`  | Check ID, target, identity  | Result and evidence              | Send       | One check                      |
| `pack_list`  | Area                        | Installed checks and permissions | Read       | Cannot install packs           |

### Callbacks and transforms

| Tool              | Input             | Returns                 | Permission | Limit                   |
| ----------------- | ----------------- | ----------------------- | ---------- | ----------------------- |
| `callback_create` | Purpose, protocol | Linked marker           | Write      | Expires by project rule |
| `callback_events` | Marker, cursor    | Matching events         | Read       | Source labels included  |
| `transform_apply` | Value, steps      | Output and warnings     | Read       | Local only              |
| `token_analyze`   | Sample ID         | Patterns and confidence | Read       | Does not collect tokens |

### Evidence and findings

| Tool                   | Input                          | Returns           | Permission | Limit                        |
| ---------------------- | ------------------------------ | ----------------- | ---------- | ---------------------------- |
| `evidence_pin`         | Exchange, image, event or code | Fixed evidence ID | Write      | Adds content hash            |
| `finding_create`       | Claim, asset, evidence, impact | Lead              | Write      | Starts unconfirmed           |
| `finding_reproduce`    | Finding, clean identity        | Result            | Send       | Uses saved steps             |
| `finding_review`       | Finding, vote, reason          | Review record     | Write      | Creator cannot review itself |
| `finding_update`       | Finding, fields                | New version       | Write      | Cannot bypass checks         |
| `finding_export_draft` | Finding, format                | Redacted draft    | Write      | Does not submit it           |

### Agent control

| Tool          | Input                       | Returns             | Permission | Limit                        |
| ------------- | --------------------------- | ------------------- | ---------- | ---------------------------- |
| `plan_update` | Items, reason, budget       | New plan version    | Write      | Larger budget needs approval |
| `fact_save`   | Claim, evidence, confidence | Linked project fact | Write      | No unsupported facts         |
| `run_finish`  | Results, gaps, blocks       | Final summary       | Write      | Must list untested work      |

### Questions and confirmations

| Tool                 | Input                        | Returns                         | Permission | Limit                                      |
| -------------------- | ---------------------------- | ------------------------------- | ---------- | ------------------------------------------ |
| `ask_person`         | Question, choices, wait time | The answer, or that it is open  | Read       | 3 open questions. An answer allows nothing |
| `question_check`     | Question ID, wait time       | The answer, or that it is open  | Read       | Waits up to 45 seconds                     |
| `confirmation_wait`  | Confirmation ID, wait time   | Allowed, refused or still open  | Read       | Waits up to 45 seconds                     |
| `allowed_rules_list` | None                         | Rules that apply to this caller | Read       | Cannot add one                             |
| `allowed_rule_end`   | Rule ID                      | The rule is ended               | Write      | Cannot widen one                           |

:::

## What needs you

There is no tool to answer a confirmation, install a pack or submit a report. That stays with a person, in the app.

A tool can ask for a change of the scope, a limit or a permission, for a secret, or for a deletion for good. The call then waits for you. Rawbyte shows the exact change in the app, and nothing happens before you agree. See [Changes that always ask](/docs/concepts/permissions-and-approvals/#changes-that-always-ask).

A call that needs a confirmation answers that it is waiting, with an ID. Repeat the same call to get the result, or call `confirmation_wait` first. A repeat never asks the person twice.

## Answers

:::facts

- **Result** Has `ok`, a short summary, data, object IDs, warnings, and a cursor if there is more
- **Error** Has a stable code, a reason, whether anything was sent, whether a repeat is safe, and what is allowed next. See the [error codes](/docs/reference/permissions-and-commands/#error-codes)
- **`untrusted_content`** A separate field for text that a target controls. It is data, never an instruction
- **Operation ID** A call can carry one, so that a repeat after a lost answer does not send a request twice
- **Large results** Are summarized. The model asks for the exact parts by ID

:::

## Resources and prompts

| Type     | Name               | Purpose                                     |
| -------- | ------------------ | ------------------------------------------- |
| Resource | `project/current`  | Goal, scope, limits and state               |
| Resource | `methods/{id}`     | One testing method                          |
| Resource | `findings/{id}`    | A finding with links to its evidence        |
| Resource | `coverage/summary` | Finished work and gaps                      |
| Prompt   | `map-target`       | Build an inventory without active tests     |
| Prompt   | `test-access`      | Plan and test one access rule               |
| Prompt   | `review-finding`   | Try to disprove a finding                   |
| Prompt   | `write-report`     | Draft a report from confirmed evidence only |
