---
title: Move from Caido
description: Find the Rawbyte counterpart of each familiar Caido feature, translate HTTPQL queries, and see what does not transfer.
section: Guides
order: 6
---

Caido and Rawbyte share many ideas: a query language, visual workflows and an engine that can run elsewhere. The biggest difference is the [scope](/docs/workbench/scope/). It is more than a filter on the history: Replay, Fuzz, scans and agents cannot leave it.

## Where things are

| In Caido              | In Rawbyte                                                                                                                 |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| HTTP history          | [Traffic](/docs/workbench/traffic/)                                                                                        |
| Intercept             | The **Intercept** tab in [Traffic](/docs/workbench/proxy-and-intercept/)                                                   |
| Scope presets         | [Scope](/docs/workbench/scope/), one for each project, enforced for every tool                                             |
| Sitemap               | [Map](/docs/workbench/map/)                                                                                                |
| Replay                | [Replay](/docs/workbench/replay/)                                                                                          |
| Automate              | [Fuzz](/docs/workbench/fuzz/)                                                                                              |
| Match and Replace     | [Rules](/docs/workbench/rules/)                                                                                            |
| Workflows             | [Flows](/docs/workbench/flows/) for processes, and saved chains in the [Decoder](/docs/workbench/decoder/) for conversions |
| Environment variables | [Variables](/docs/reference/variables/)                                                                                    |
| Findings              | [Findings](/docs/workbench/findings/)                                                                                      |
| Plugins               | [Packs](/docs/packs/overview/) and [scripts](/docs/workbench/scripts/)                                                     |
| Remote instance       | [Remote engine](/docs/workbench/remote-engine/), controlled from the desktop app                                           |

To keep your shortcuts, choose the Caido preset under **Settings**, **Shortcuts**.

## From HTTPQL to Rawbyte queries

Rawbyte uses short operators in place of words:

| HTTPQL                          | Query                  |
| ------------------------------- | ---------------------- |
| `req.host.eq:"api.example.com"` | `host:api.example.com` |
| `req.path.cont:"admin"`         | `path~admin`           |
| `req.method.ne:"GET"`           | `-method:GET`          |
| `resp.code.gte:400`             | `status>=400`          |
| `req.query.cont:"debug"`        | `query~debug`          |
| `req.path.regex:"v[0-9]+"`      | `path=/v[0-9]+/`       |

Terms next to each other mean **and**. Write `or` between two terms, and use parentheses to group them. The query bar suggests fields while you type, and [Query language](/docs/reference/query-language/) has the whole syntax.

## Import your traffic

1. Export from Caido as HAR, raw HTTP, a Postman collection or Burp XML, or copy single requests as cURL.
2. Choose **Import** in an open project.

Imported traffic is untrusted data. It has its own source, and nothing in it runs.

## What works differently

:::facts

- **Desktop app only** There is no web interface to open in a browser, also for a remote engine
- **Findings have states** A result starts as a lead and needs a clean replay before a person can confirm it
- **No paid plan** Nothing depends on an account or a license key

:::

## What does not transfer

- Projects, workflows and plugins of Caido
- Scope presets, which you enter again as [scope rules](/docs/reference/scope-rules/)
- The certificate. Rawbyte creates its own. Remove Caido's where you no longer need it

## Use both for a while

Give their proxies different ports, or set one as the upstream proxy of the other.
