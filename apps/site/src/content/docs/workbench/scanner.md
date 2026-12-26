---
title: Scanner and crawler
description: Run passive and active checks, crawl an app, find hidden paths, and keep a scan inside its budget and scope.
section: Workbench
order: 1
group: Automate
nav: Scanner
---

The scanner looks for known kinds of weaknesses, and the crawler finds pages to test. Both work inside the scope and a budget that you set.

## Choose the kind of work

| Kind              | Sends traffic | What it does                                                              |
| ----------------- | ------------- | ------------------------------------------------------------------------- |
| Passive checks    | No            | Read traffic that you already recorded                                    |
| Active checks     | Yes           | Send the tests that you chose                                             |
| Crawler           | Yes           | Follows links, forms and scripts in a real browser                        |
| Content discovery | Yes           | Looks for paths, parameters, hosts and backup files that nothing links to |

Start with passive checks. They can also run while you browse.

The checks come from [packs](/docs/packs/overview/). The six official ones contain 145.

## Start a scan

1. Choose **New scan**.
2. Choose the targets. Only targets in scope are offered.
3. Choose the [identities](/docs/workbench/identities/), if the scan should be signed in.
4. Choose a policy, or pick checks one by one.
5. Set the request budget, and a schedule if you want one.
6. Read the summary, then start.

You see the current check, the requests used, the rate, what was skipped and how much is left. **Pause scan** finishes the current safe step first. **Stop scan** ends at once. Both keep the results.

## Reuse your choices

A **scan policy** is a readable file. It lists the checks, their strength, the highest risk level, the request budget and the parameters to leave alone. You can share it and keep it in version control.

A check with high risk always asks you, whatever the policy says.

## Scan behind a login

The scan checks the login while it runs, and stops when it fails. Otherwise it would test the login page a thousand times and report that all is well.

The crawler uses safe test data in forms. It avoids links and buttons for logout, deletion, payment and messages. It cannot recognize all of them, so exclude what must not be clicked, and scan a test system if there is one.

You can also scan one step inside a [flow](/docs/workbench/flows/). Rawbyte repeats the earlier steps, so that the tested one stays valid.

## Read the results

Each candidate shows the check, the exact requests, the confidence, and why the check reported it. It is a lead. The scanner never confirms its own result.

:::facts

- **It is real** Reproduce it, and continue in [Findings](/docs/workbench/findings/)
- **It is wrong** Mark it as a false positive. Choose where that applies, give a reason and, if you want, an end date. You can undo it

:::

## What a scan cannot tell you

A clean scan means that the chosen checks found nothing on the pages they reached. It says little about access rules and business logic. The [coverage board](/docs/workbench/coverage/) shows what was not tested.

## Scan in a build pipeline

[Scan in CI](/docs/guides/scan-in-ci/) shows the setup.

## When something goes wrong

| What you see                         | What to do                                                                                           |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| The crawler finds few pages          | The app may need a login, or builds its pages with scripts. Use the browser crawler with an identity |
| It never ends                        | Calendars and filters create endless pages. Exclude them, or lower the depth                         |
| Hidden paths are reported everywhere | The server answers every path with success. Calibrate the discovery again                            |
| The scan stopped early               | The budget is used up, the login failed, or the target suffered. The scan names the reason           |
