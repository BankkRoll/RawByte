---
title: AI and your data
description: What leaves your computer when you use AI in Rawbyte, how to check it first, and how to keep a project completely local.
section: Guides
order: 3
---

An AI model has to read something to help you. With a cloud provider, that text leaves your computer. This guide shows what is sent, how to control it, and how to keep everything local.

## What each connection sends

| Connection                                | Receives project data        | Leaves your computer                      |
| ----------------------------------------- | ---------------------------- | ----------------------------------------- |
| No provider                               | No                           | Nothing                                   |
| A model on this computer                  | Yes                          | Nothing                                   |
| A model on another machine                | Yes                          | Yes, to that machine                      |
| A cloud provider with your key            | Yes                          | Yes, to the provider                      |
| Claude Code or Codex, started by Rawbyte  | Yes                          | Yes, through that program to its provider |
| An MCP client that you paired             | What you granted             | Usually yes, to the client's own provider |
| An outside MCP server that the agent uses | Only what you allowed for it | Yes, if the server is remote              |

The maintainers of Rawbyte receive nothing in any of these cases.

## What the model reads

The model receives your instructions, the name that you entered for it, the scope, and the parts of the project that the task needs: requests, responses, source code, notes and findings. Long results are sent as a summary first. The model has to ask for more.

The context list in the agent panel shows which facts, requests and files the model can see. Remove what it does not need.

## Secrets become labels

Passwords and tokens that Rawbyte knows are replaced before anything is sent:

```text
Authorization: Bearer {{admin.token}}
```

The agent can use the account without seeing the token. If it asks to see a secret, you decide in a system window. The real value is added when the request is sent to a target in scope.

This protects known secrets only. It does not recognize every secret, and personal data on a page is not a secret to Rawbyte. [Secrets and labels](/docs/concepts/secrets-and-labels/) lists what redaction misses.

## Check before you send

- **The preview** shows the exact text after redaction. Look at it when you start with a new target.
- **Rules for each host** decide what may be sent. Block the hosts that hold patient or payment data, for example.
- **The usage history** is stored on your computer, with tokens and costs. Prices are estimates.

## Keep a project local

1. Connect a [local model](/docs/guides/connect-ai/).
2. Open **Settings**, then **AI**, and turn on **local only** for the project.

The switch works at the network level and not in the settings of a provider. It blocks every cloud provider, every fallback and every remote MCP server. An address on another machine counts as remote.

## Ask before you use a cloud model

A contract or a program can forbid sending data to third parties. Before you connect a cloud model to a client's project, check:

1. Does the contract allow another company to process the data?
2. How long does the provider keep the data, and does it use the data for training? This often differs between a free account, a paid plan and an API key.
3. In which country is the data processed?
4. Can you do the same with test accounts and invented data?

If one answer is unclear, use a local model.

> [!WARNING]
> What was sent to a provider cannot be called back. If you sent a live secret by accident, treat it as leaked: tell the owner, and have it replaced.

The [privacy policy](/privacy/#5-ai-providers) has the short version of this page.
