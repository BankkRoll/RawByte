---
title: Connect an AI provider
description: Connect a local model or a cloud provider, choose a model for each job, set a spending limit and start a first agent run.
section: Guides
order: 2
nav: Connect an AI
---

Rawbyte works without AI. If you want an agent to help, connect a model of your choice. This guide covers local models and cloud providers. Read [AI and your data](/docs/guides/ai-privacy/) before you use it on a client's system.

## Choose a connection

| Connection                         | You need                                                   | Data goes to    |
| ---------------------------------- | ---------------------------------------------------------- | --------------- |
| Ollama, LM Studio, llama.cpp, vLLM | The program and a downloaded model                         | Your computer   |
| OpenAI                             | An API key, a ChatGPT plan, or your own Codex installation | OpenAI          |
| Claude                             | An API key, or your local Claude Code install              | Anthropic       |
| Google, OpenRouter, Bedrock, Azure | Your own key or cloud credentials                          | That provider   |
| A compatible endpoint              | Its address, and a key if it asks for one                  | Whoever runs it |

For Claude, we suggest an API key. [Your local Claude Code install](#use-your-local-claude-code-install) is the other way.

## Connect a local model

1. Install one of the programs above and download a model there. In Ollama, for example, start the program and run `ollama pull` with the name of a model.
2. Open **Settings**, then **AI**, and add the provider.
3. Rawbyte reads the memory and the graphics hardware of your computer and suggests models that fit, with a reason for each.
4. Run the connection test. It lists the models and checks what they can do. It sends no project data.

> [!NOTE]
> An endpoint on another machine is not local, even inside your own network. Rawbyte treats it as remote, and **local only** blocks it.

## Connect a cloud provider

1. Create a key in the provider's console. Give it a spending limit there as well.
2. Open **Settings**, then **AI**, add the provider and enter the key. Rawbyte stores it in the system keychain and does not show it again.
3. Run the connection test.
4. Set a spending limit. Rawbyte asks for one before the first run that costs money.

## Use your local Claude Code install

If you already use [Claude Code](https://code.claude.com/docs/en/overview), Rawbyte can run the copy on your computer, unchanged. Choose **Use your local Claude Code install** under **Settings**, then **AI**.

Know this before you choose it:

- **It counts toward the limits of your own plan.** An agent makes many more calls than a chat, so a run can use them up. Rawbyte limits how many agents run on it at once.
- **Anthropic's terms apply to you.** Read [its rules for sign-in and use](https://code.claude.com/docs/en/legal-and-compliance), and decide whether they fit your work. Anthropic points developers of products to API keys, which is why we suggest a key.
- **Rawbyte never sees your login.** You sign in to Claude Code itself. If it is not signed in, Rawbyte tells you to run `claude` in your terminal. There is no sign-in for Claude in Rawbyte.
- **Only Rawbyte's tools work in it.** Its own tools for commands, files and the web are off in this mode, because they would go around the scope. The confirmations are the same as for any other agent.

Rawbyte is not made, endorsed or supported by Anthropic.

A local Codex install works in a similar way. It counts toward the limits of your plan, OpenAI's terms apply to you, and Rawbyte never sees your login.

## Choose a model for each job

Different jobs need different models. These are good starting points:

| Job                                     | Suggested model                          |
| --------------------------------------- | ---------------------------------------- |
| Tags, summaries, finding secrets        | A small local model                      |
| Planning, reading code, difficult tests | A strong local or cloud model            |
| Challenging a finding                   | Another model than the one that found it |
| Writing the report                      | Your choice                              |

You can also set a fallback for the case that a model is not available. Rawbyte never switches from a local model to a cloud model without your permission.

The facts of a test belong to the project and not to the chat. You can change the model in the middle of the work and keep everything.

## Start a first run

1. Open a project with a confirmed scope. An app of your own or a [practice lab](/docs/project/practice-labs/) is ideal.
2. Press `Ctrl+J`, or `Cmd+J` on macOS, to open the agent.
3. Leave the mode at **Ask**. The agent then proposes each request and waits for you.
4. Give it a narrow task, such as: "Check whether Mia can read private notes of other users. Do not change any data."
5. Read each action before you allow it. The card shows the target, identity, risk and request. **Decline with a message** tells the agent what to do instead.

[Agent](/docs/workbench/ai-agent/) describes the panel, and [Working with an agent](/docs/concepts/working-with-an-agent/) explains how to give good instructions.

## When something goes wrong

| What you see                                | What to do                                                                                                                                   |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| The connection test fails for a local model | Check that the program runs and that the address and port are right                                                                          |
| The key is refused                          | Create a new key. Check that your account may use the API                                                                                    |
| The model cannot use tools                  | Choose another model. An agent run needs one that can call tools                                                                             |
| **The model refused**                       | Some providers refuse security work even when it is authorized. Choose another model, or stop the run. Rawbyte does not disguise the request |
| The run stops because of the limit          | Raise the spending limit, or use a smaller model for simple jobs                                                                             |
| Claude Code is not signed in                | Run `claude` in your terminal and sign in there                                                                                              |
| Your plan limit is reached                  | Wait until it is renewed, or choose another connection                                                                                       |
| A provider is blocked                       | **Local only** is on for this project                                                                                                        |
