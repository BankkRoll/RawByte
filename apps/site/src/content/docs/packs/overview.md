---
title: Packs
description: What packs add to Rawbyte, how to install and update them safely, what each check has to state, and which tools they connect.
section: Packs
order: 1
---

A pack adds checks, screens and adapters for one area of testing. Packs are updated separately from the app, so new checks reach you without waiting for a release.

## The official packs

| Pack                                 | Covers                                                                         | Checks |
| ------------------------------------ | ------------------------------------------------------------------------------ | ------ |
| [Web](/docs/packs/web/)              | Injection, scripts in pages, access, sign-in, sessions and business logic      | 42     |
| [API](/docs/packs/api/)              | REST, GraphQL, gRPC and WebSocket                                              | 20     |
| [Infra](/docs/packs/infrastructure/) | Request boundaries, caches, races, cloud, DNS, TLS and services                | 19     |
| [Chain](/docs/packs/chain/)          | Smart contracts and the services around them, on a local copy                  | 20     |
| [Tools](/docs/packs/tools/)          | Command-line tools, build pipelines, dependencies, AI features and MCP servers | 25     |
| [Client](/docs/packs/client/)        | Browser features, desktop and mobile apps, and privacy                         | 19     |

[WAF Lab](/docs/packs/waf-lab/) explains why a firewall blocked a request.

## Install a pack

1. Open **Packs** and look at the **Available** tab, or choose **Install pack** for a file.
2. Read the review. It lists the publisher, the signature, the permissions, the tools, the network use, the licenses and the files.
3. Install the pack only if each permission makes sense for what it does.

Nothing of the pack runs before you finish the review, and nobody can install one without you.

You can also use an index of your own, for example for the private packs of your team. The same checks apply.

## Run a check

- **On one request:** select it, and choose the check.
- **On many:** choose the checks in a [scan](/docs/workbench/scanner/).
- **With an agent:** name the kind of weakness in the task.

Each result is a lead with its evidence. If a check does not have the proof that it requires, it says so.

## Risk

The risk describes the test, not the severity of the weakness:

| Risk        | Meaning                                                                               |
| ----------- | ------------------------------------------------------------------------------------- |
| Passive     | Sends nothing new to the target application. It may read public records, such as DNS  |
| Low, Medium | Follows the [mode](/docs/concepts/permissions-and-approvals/#four-modes) that you set |
| High        | Asks you when an agent, script or pack wants to run it                                |
| Fork only   | Runs on a local copy of a blockchain and cannot reach a public one                    |

## What each check states

Every check says what it looks for, what it sends, its risk, what counts as proof, which harmless things look similar, when it stops, and how to fix the weakness.

It has to find the planted problem in a vulnerable test app and stay silent on the fixed one. The [practice labs](/docs/project/practice-labs/) show how that works.

## What limits a pack

:::facts

- **Sandbox** Its code has no direct access to files or the network. Its connections go through the [gate](/docs/concepts/scope-and-gate/), inside your scope
- **Secrets** It never receives the value, only the label
- **Signature** It is signed and pinned to the version that you installed. If a publisher's key is stolen, it can be revoked. Rawbyte then refuses the packs that were signed with it

:::

## Update, go back, remove

The **Updates** tab shows what changed. New permissions come first and need their own approval. If an update causes trouble, go back to the version before.

Your results stay in the project, also after you remove the pack.

## Connect tools that you already use

Packs can connect tools such as Nuclei, Semgrep, sqlmap, Nmap, Foundry, Slither, Frida and Trivy. Rawbyte finds an installed version. If there is none, it asks before it downloads one, checks its hash and shows its license.

The tools run in the sandbox, and their traffic has to go through the gate. Their results use the same form as every other lead, with the original output as evidence.

Some rule collections do not allow redistribution, so you download them from their publisher.

To make a pack of your own, see [Write a pack](/docs/guides/write-a-pack/).
