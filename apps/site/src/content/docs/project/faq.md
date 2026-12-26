---
title: Frequently asked questions
description: Short answers about cost, licenses, AI, your data, permission to test, and how Rawbyte relates to other security tools.
section: Project
order: 7
nav: FAQ
---

## Cost and license

### Does it cost anything?

No. There is no paid version, no license key and no locked feature. Models from a cloud provider cost what the provider charges you.

### Do I need an account?

No. The app opens without one and works offline. A login is needed only for an AI provider that you choose.

### May I use it for paid work?

Yes, without conditions on your reports or results. See [Licenses](/docs/project/licenses/).

### Why the AGPL?

A workbench that opens encrypted traffic should be open to inspection, and so should every changed version. The AGPL requires that also from those who offer a changed version as a service.

The pack SDK has the more permissive Apache-2.0 license, so that you can choose the license of your own packs.

## Getting started

### Which systems does it run on?

Windows, macOS and Linux, on x64 and ARM64 processors. [Supported systems](/docs/reference/supported-systems/) has the versions.

### Why does Windows or macOS warn me about Rawbyte?

Rawbyte has no paid certificate from Microsoft's or Apple's programs, so they cannot name a publisher. Check the [checksum and the build provenance](/docs/start/verify-a-download/) before you open the file.

Then the pages for [Windows](/docs/start/install-windows/) and [macOS](/docs/start/install-macos/) show how to continue without turning any protection off.

### Why does my antivirus program warn me?

Security tools contain texts and functions that look like attacks. [Verify the download](/docs/start/verify-a-download/) first. If it is genuine, you can allow this one file. If it is not, delete it.

### Can I bring my work from another tool?

Traffic, yes. Rawbyte imports HAR, cURL, raw HTTP, Postman collections and Burp XML. There are guides for [Burp Suite](/docs/guides/move-from-burp/) and [Caido](/docs/guides/move-from-caido/).

## AI

### Do I need AI?

No. Every feature works completely by hand. The agent uses the same commands as you, and you can turn it off.

### Can I use my Claude subscription?

Through [your local Claude Code install](/docs/guides/connect-ai/#use-your-local-claude-code-install). It counts toward the limits of your plan, and Anthropic's terms apply to you. For Claude, we suggest an API key.

### Can an agent change my scope?

Only if you confirm it. An agent may ask, and Rawbyte shows you the exact difference in the app. There is no "allow all" for such changes. See [Permissions and approvals](/docs/concepts/permissions-and-approvals/).

## Your data

### What data leaves my machine?

Only what you send or allow. There is no telemetry, no usage statistics and no automatic crash upload.

| Destination                             | When                                                                    |
| --------------------------------------- | ----------------------------------------------------------------------- |
| Your targets                            | When you, or something you allowed, sends a request                     |
| An AI provider                          | Only if you connect a cloud model. It receives what the agent reads     |
| Your callback listener or remote engine | Only if you set one up                                                  |
| Download sources                        | When you allow an update check, or agree to an update, a pack or a tool |

The [privacy policy](/privacy/) has the complete list.

### Is a project encrypted?

Only if you turn it on. A project contains live secrets, so do one of these two: turn on encryption for the project and write down its recovery key, or keep the project on an encrypted disk. See [Projects and storage](/docs/concepts/projects-and-storage/).

## Testing

### Is this legal?

The tool is, in most places.

Testing a system without permission is a crime in many countries, and some also restrict the tools. Check the law where you are, and read [Authorized use](/docs/start/authorized-use/).

### Will it find vulnerabilities by itself?

It finds leads. Access rules and business logic need somebody who understands what the app is supposed to do. A scanner and an agent help with that, but they do not replace it.

### Can I trust the scope check?

It checks every connection, and it has limits that you should know, for example with encrypted traffic. Read the [known limits](/docs/concepts/scope-and-gate/#known-limits), and [report](/docs/project/security/) any way around it.

## The project

### How does it relate to other tools?

Many of the ideas here come from other good tools:

:::facts

- **[Burp Suite](https://portswigger.net/burp)** A mature and widely used workbench with a free edition and commercial ones
- **[ZAP](https://www.zaproxy.org/)** A free, open-source proxy and scanner with a long history and many add-ons
- **[Caido](https://caido.io/)** A modern workbench with a query language and visual workflows
- **[mitmproxy](https://www.mitmproxy.org/)** A free, open-source proxy that is strong in scripting
- **[Nuclei](https://github.com/projectdiscovery/nuclei)** Runs community templates in large numbers

:::

Several of them also have AI features, an MCP server or limits on scope, so none of these ideas is new here.

What Rawbyte offers is one combination: completely open source, complete by hand, free choice of the model including local ones, one enforced scope for people and agents, and findings that need a clean replay. Whether that is worth a change depends on your work.

### How can I help?

Try to break it, use the practice labs, and report what is unclear in these pages. [Contributing](/docs/project/contributing/) explains what is likely to be accepted.
