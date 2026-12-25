---
title: Move from Burp Suite
description: Find the Rawbyte counterpart of each familiar Burp Suite tool, import your existing traffic, and see what does not transfer.
section: Guides
order: 5
nav: Move from Burp
---

If you know Burp Suite, most of Rawbyte will look familiar. This guide shows where to find each tool, how to bring your traffic along, and what works differently.

## Where things are

| In Burp Suite                     | In Rawbyte                                                                    |
| --------------------------------- | ----------------------------------------------------------------------------- |
| Proxy history                     | [Traffic](/docs/workbench/traffic/)                                           |
| Proxy intercept                   | The **Intercept** tab in [Traffic](/docs/workbench/proxy-and-intercept/)      |
| Target scope                      | [Scope](/docs/workbench/scope/), which is enforced for every tool             |
| Site map                          | [Map](/docs/workbench/map/)                                                   |
| Repeater                          | [Replay](/docs/workbench/replay/), where each send is kept as a version       |
| Intruder                          | [Fuzz](/docs/workbench/fuzz/)                                                 |
| Scanner                           | [Scanner](/docs/workbench/scanner/) and [Packs](/docs/packs/overview/)        |
| Collaborator                      | [Callbacks](/docs/workbench/callbacks/), on a server that you run             |
| Decoder and Comparer              | [Decoder](/docs/workbench/decoder/), and **Compare selected** in every list   |
| Sequencer                         | The token analysis in the [Decoder](/docs/workbench/decoder/)                 |
| Match and replace                 | [Rules](/docs/workbench/rules/)                                               |
| Session handling rules and macros | [Identities](/docs/workbench/identities/) and [Flows](/docs/workbench/flows/) |
| Extensions                        | [Packs](/docs/packs/overview/) and [scripts](/docs/workbench/scripts/)        |

## Keep your shortcuts

Open **Settings**, then **Shortcuts**, and choose the Burp preset. `Ctrl+R` for Replay and `Ctrl+I` for Fuzz are the same in both tools anyway.

## Import your traffic

1. In Burp, select the items in the proxy history or site map, open the context menu and save the selected items as an XML file. Keep the option that encodes requests and responses in Base64, so that the exact bytes survive.
2. In Rawbyte, open or create a project and choose **Import**.
3. Choose the file. Rawbyte shows what it found before it adds anything.

Imported traffic has its own source, so it stays separate from what you record now. It counts as untrusted data, and nothing in it runs.

> [!WARNING]
> The file contains every token and password in the traffic. Delete it after the import.

## What works differently

**The scope blocks.** In Rawbyte, Replay, Fuzz, scans and agents cannot reach a target outside the scope. Set the scope first, or nothing is sent. Your own browsing may still leave it. Hosts outside the scope then stay encrypted, and Rawbyte records only that you connected.

**Requests have a speed limit.** The default is 5 requests per second and host. Raise it in [Scope](/docs/workbench/scope/) if the program allows more.

**A scan result is a lead.** It becomes a confirmed finding only after a clean replay and a person's decision. See [Evidence and findings](/docs/concepts/evidence-and-findings/).

**Filters are text.** Instead of a filter window, you type a query:

| Query                             | Finds                                             |
| --------------------------------- | ------------------------------------------------- |
| `scope:in -type:(image,css,font)` | Traffic in scope without images, styles and fonts |
| `has:param status:200`            | Requests with parameters that were answered       |
| `body~"session" host:example.com` | A word in the body                                |

## What does not transfer

- **Burp project files.** Rawbyte reads the XML export, not the project file itself.
- **Extensions.** They are written for Burp's interface. Look for a pack, or [write one](/docs/guides/write-a-pack/).
- **Scan configurations, macros and session rules.** Set them up again as policies, flows and identities.
- **Findings.** Import the traffic behind them, and reproduce them. A finding needs its own proof here.
- **The certificate.** Rawbyte has its own. Remove Burp's certificate where you no longer need it.

You can use both tools for a while. Give their proxies different ports, or set one as the upstream proxy of the other.
