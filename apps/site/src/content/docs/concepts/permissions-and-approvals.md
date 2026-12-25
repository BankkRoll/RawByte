---
title: Permissions and approvals
description: What an agent, script or pack may do in each mode, when Rawbyte asks you, and what "allow all of this kind" covers.
section: Concepts
order: 2
nav: Permissions
---

This page explains who may do what in Rawbyte: the five classes of action, the four modes, the full decision table, and the answers that you can give when Rawbyte asks.

## Five classes of action

| Class       | Covers                                                       |
| ----------- | ------------------------------------------------------------ |
| Read        | Looking at project data                                      |
| Write       | Changing data in the project                                 |
| Send        | Contacting a target                                          |
| Sensitive   | Revealing a secret, or changing scope, limits or permissions |
| Destructive | Changing state on the target, or deleting data for good      |

They are separate grants. A program that may read your traffic cannot send any, and one that may send cannot see a password.

Each action also has a risk level: passive, low, medium or high. High risk means that the test could change or disturb the target.

## Four modes

The mode applies to everyone who is not a person: the agent, scripts, packs and connected programs. You choose it beside the message box in the agent panel.

| Mode          | In short                                                           |
| ------------- | ------------------------------------------------------------------ |
| Off           | Nothing runs                                                       |
| Watch         | Reads and suggests. Sends nothing, reveals nothing                 |
| Ask           | Proposes each request and waits. This is the default               |
| Auto in scope | Works alone inside a plan that you approved, and asks for the rest |

## The decision table

An action can match several rows. A high-risk request with another account matches at least three. The strictest answer wins, and an action that matches no row is refused. In the mode **Off**, everything is refused.

| Action                              | You            | Watch    | Ask            | Auto in scope  | Allow all of this kind   |
| ----------------------------------- | -------------- | -------- | -------------- | -------------- | ------------------------ |
| Read project data                   | Allowed        | Allowed  | Allowed        | Allowed        | Not needed               |
| Ask you a question                  | Allowed        | Allowed  | Allowed        | Allowed        | Not needed               |
| Stop its own job                    | Allowed        | Allowed  | Allowed        | Allowed        | Not needed               |
| Change notes or tags, with undo     | Allowed        | Asks you | Allowed        | Allowed        | Same command, 25 times   |
| Change local data without undo      | Allowed        | Asks you | Asks you       | Asks you       | Same command, 25 times   |
| Send a read request in scope        | Allowed        | Blocked  | Asks you       | Within budget  | Same host, 250 requests  |
| Send a request that changes state   | Allowed        | Blocked  | Asks you       | If in the plan | Same target, 50 requests |
| Use another identity                | Allowed        | Blocked  | Asks you       | If in the plan | Same host, 250 requests  |
| Run a high-risk check               | Allowed        | Blocked  | Asks you       | Asks you       | Same action, 10 times    |
| Test for denial of service          | Off by default | Blocked  | Off by default | Off by default | Never                    |
| Send out of scope                   | Blocked        | Blocked  | Blocked        | Blocked        | Never                    |
| Reveal a secret                     | Asks you       | Blocked  | Asks you       | Asks you       | Same action, 10 times    |
| Change scope, limits or permissions | Asks you       | Asks you | Asks you       | Asks you       | Never                    |
| Delete data for good                | Asks you       | Asks you | Asks you       | Asks you       | Never                    |
| Answer a confirmation or question   | Allowed        | You only | You only       | You only       | Never                    |

- **Within budget** and **If in the plan** mean that the action goes ahead when the plan that you approved covers it. Otherwise Rawbyte asks.
- **Off by default** means that nobody can do it until a person switches it on for the project. Some tests can take a service down. Even then, an agent has to ask each time.
- The column **You** is about a person working in the app. Your own click is the decision, so nothing asks you again, except for the three rows that say **Asks you**. The scope applies to you as well.

## Plans

A plan is what makes **Auto in scope** useful without handing over control. You approve a list: how many requests, which identities, and which changes on which targets. Inside it the agent works alone. Outside it the agent asks.

A plan starts with 250 requests unless you choose another number, and lasts two hours at most.

## When Rawbyte asks

Rawbyte writes the question itself, from the real action and not from the words of the agent. You see who asks, what would happen, the target, the identity, the risk and the number of requests. Text from an agent or a target is marked as such and stands apart.

| Answer                     | Effect                                            |
| -------------------------- | ------------------------------------------------- |
| **Allow once**             | Allows this one action                            |
| **Allow all of this kind** | Allows it and adds a rule for actions like it     |
| **Decline**                | Refuses it                                        |
| **Decline with a message** | Refuses it and tells the agent what to do instead |

No answer means no. A confirmation that runs out, or that is open when you close Rawbyte, counts as refused.

"Once" belongs to the exact action: project, command, input, target, identity, body, risk and number of requests. If one of them changes, you are asked again. A program cannot show you a harmless request and send another one.

## What "all of this kind" covers

Rawbyte derives the rule from the action in front of you and shows it in words before you agree. An agent cannot suggest or widen a rule. The widest rule depends on the action:

| Action                            | The rule covers                                             | Limit        |
| --------------------------------- | ----------------------------------------------------------- | ------------ |
| Change local data                 | The same command on any item of the project                 | 25 times     |
| Send a read request               | The same command to the same protocol, host and port        | 250 requests |
| Use another identity              | The same command to the same place, with that identity only | 250 requests |
| Send a request that changes state | The same command and method to exactly the same target      | 50 requests  |
| Run a high-risk check             | Exactly this action, with nothing changed                   | 10 times     |
| Reveal a secret                   | Exactly this action, with nothing changed                   | 10 times     |

A destructive command, or an action with more than five targets, also gets a rule for exactly this action only.

Every rule has these borders:

- **One holder.** It belongs to the agent, client, script or pack that asked, and to nobody else.
- **An end.** It ends with the run, after two hours at most. A rule for read requests can last until a date that you choose, up to 30 days ahead. Only the built-in agent and paired clients can get one, and you are asked before it starts.
- **No higher risk.** An action with a higher risk, another identity or a new reason to ask is not covered.
- **No way around the table.** A rule answers what the table would ask. What the table blocks stays blocked, and nothing leaves the scope.

The rules that apply are listed beside the message box, with their use so far. **Revoke** ends one at once.

## Manage permissions

**Settings**, **Permissions** shows everything that you allowed, in one place:

- **Standard mode** for new conversations
- **Active rules**, with who holds each one, what it covers, how often it was used and when it ends. **Revoke** ends one, and **Revoke all** ends every one
- **Connected clients** and what each may do
- **Latest answers** that you gave

Taking a permission away works at once. Giving more asks you first.

## Changes that always ask

An agent may ask to change the scope, a limit or a permission, to resume after **Stop**, or to delete data for good. It never does so without you, in any mode:

- **There is no "all of this kind".** Every change gets its own answer.
- **You see the difference.** Rawbyte shows what is added, removed or raised, and warns you about wide rules, unusual names and removed exclusions.
- **You answer in the app.** The question of an agent appears in its conversation, and in the waiting list when that conversation is not open. Your own change asks where you make it. No agent, script, pack or outside client can answer.

A change that only makes a rule stricter needs no confirmation. Revealing a secret also asks, for you and for an agent. You can allow the same secret again, up to 10 times.

## The same for every program

Rawbyte's own agent and outside MCP clients, such as Claude Code or Codex, use the same tools, the same table and the same confirmations. The confirmation appears in Rawbyte and never in the outside program. If Rawbyte is not open, a request that needs you is refused with an error that says so.

No agent, model, page or client can answer a confirmation, neither its own nor that of another program.

## Fewer questions

People who are asked too often stop reading. Rawbyte therefore limits each program:

- Equal requests are joined into one confirmation.
- At most 8 confirmations can be open, and 20 new ones in ten minutes.
- After three refusals in a row the program is paused, until you let it ask again.

An agent can also ask you a **question**, for example which of two accounts it should use. It looks different from a confirmation. Your answer is only information and allows nothing.

## The activity record

Each action and each refusal is recorded with the actor, the command and the decision. For anything that sends, reveals or destroys, the record is written before the action, so a crash cannot hide it.

Each entry contains a hash, a kind of fingerprint, of the one before it. A changed or removed entry breaks the chain. Rawbyte also keeps the latest hash outside the project folder and compares it when you open the project, so that missing entries at the end are noticed on this computer. For a project that has to stand up as evidence, write down the hash or keep a backup elsewhere.

## Undo

Changes to local data can be undone, up to 200 per person or program in each project. Undo refuses when somebody else changed the same item afterwards, so it never destroys newer work. The undo history is kept in memory and ends with the session.

[Permissions and commands](/docs/reference/permissions-and-commands/) has error codes, limits and names.
