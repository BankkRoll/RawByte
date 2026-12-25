---
title: Permissions and approvals
description: What an agent, script or pack may do in each mode, when a person must decide, and what an approval covers.
section: Concepts
order: 2
---

This page explains who may do what in Rawbyte: the five classes of action, the four agent modes, the full decision table and what happens when Rawbyte asks you.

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

The mode applies to everyone who is not a person: the agent, scripts, packs and connected programs.

| Mode          | In short                                                           |
| ------------- | ------------------------------------------------------------------ |
| Off           | Nothing runs                                                       |
| Watch         | Reads and suggests. Sends nothing, reveals nothing                 |
| Ask           | Proposes each request and waits. This is the default               |
| Auto in scope | Works alone inside a plan that you approved, and asks for the rest |

## The decision table

An action can match several rows. A high-risk request with another account matches at least three. The strictest answer wins, and an action that matches no row is refused.

| Action                                    | You                       | Off     | Watch       | Ask                       | Auto in scope                                          |
| ----------------------------------------- | ------------------------- | ------- | ----------- | ------------------------- | ------------------------------------------------------ |
| Read project data                         | Allowed                   | Blocked | Allowed     | Allowed                   | Allowed                                                |
| Change local data, with undo              | Allowed                   | Blocked | Asks        | Allowed                   | Allowed                                                |
| Change local data, without undo           | Allowed                   | Blocked | Asks        | Asks                      | Asks                                                   |
| Send a request that only reads            | Allowed                   | Blocked | Blocked     | Asks                      | Allowed within the plan's budget, otherwise asks       |
| Send a request that can change the target | Allowed                   | Blocked | Blocked     | Asks                      | Allowed if the plan lists the change, otherwise asks   |
| Use another identity than its own         | Allowed                   | Blocked | Blocked     | Asks                      | Allowed if the plan names the identity, otherwise asks |
| Do something with high risk               | Allowed                   | Blocked | Blocked     | Asks                      | Asks                                                   |
| Test for denial of service                | Blocked until switched on | Blocked | Blocked     | Blocked until switched on | Blocked until switched on                              |
| Reach a target outside the scope          | Blocked                   | Blocked | Blocked     | Blocked                   | Blocked                                                |
| Show a secret                             | Allowed                   | Blocked | Blocked     | Asks                      | Asks                                                   |
| Change scope, limits or permissions       | Allowed                   | Blocked | Person only | Person only               | Person only                                            |
| Delete data for good                      | Allowed                   | Blocked | Person only | Person only               | Person only                                            |

The column **You** is about a person working in the app. Your own click is the decision, so nothing asks you again. The scope still applies to you.

Some tests can take a service down. They stay blocked for everyone until a person switches them on for the project. Afterwards an agent still has to ask each time, and Watch still blocks them.

## Plans

A plan is what makes **Auto in scope** useful without handing over control. You approve a list: how many requests, which identities, and which changes on which targets. Inside it the agent works alone. Outside it the agent asks.

A plan starts with 250 requests unless you choose another number, and lasts two hours at most.

## When Rawbyte asks

The request shows the action and the target first, then the exact change, then the reason and the risk. Text from the target stands apart, so it cannot pretend to be part of the question. You have three choices:

| Choice                              | Effect                                                                                                    |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **Approve once**                    | Allows this one action                                                                                    |
| **Approve this action for the run** | Allows exactly the same action again until the run ends, for two hours at most. Offered only inside a run |
| **Deny**                            | Refuses it. Closing the prompt does the same                                                              |

Several requests can wait at the same time. You find them under **Approvals** in the top bar. Sensitive and destructive actions are approved one at a time.

There is no "always allow". The approval belongs to the exact action: project, command, input, target, identity, body, risk and number of requests. If one of them changes, you are asked again. That stops a program from showing you a harmless request and sending another one.

Only a person can answer. An agent cannot approve its own request, nor that of another program. One caller can have at most 32 open questions, so nobody can wear you down with hundreds of prompts.

## The activity record

Each action and each refusal is recorded with the actor, the command and the decision. For anything that sends, reveals or destroys, the record is written before the action, so a crash cannot hide it.

Each entry contains a hash, a kind of fingerprint, of the one before it. A changed or removed entry breaks the chain. There is one gap: someone who removes the newest entries leaves a valid shorter chain. Only a copy of the latest hash in another place can prove that nothing is missing. For a project that has to stand up as evidence, write down the hash or keep a backup.

## Undo

Changes to local data can be undone, up to 200 per person or program in each project. Undo refuses when somebody else changed the same item afterwards, so it never destroys newer work. The undo history is kept in memory and ends with the session.

[Permissions and commands](/docs/reference/permissions-and-commands/) has error codes, limits and names.
