---
title: WAF Lab
description: Find out why a firewall blocked a request, whether the weakness behind it can still be reached, and how to close the gap.
section: Packs
order: 8
---

A web application firewall (WAF) blocks requests that look like attacks. It can hide a weakness without fixing it. WAF Lab explains why one chosen request was blocked, and whether the app behind the firewall is really safe.

> [!WARNING]
> Use it only if the owner agreed to tests of the firewall.

## Examine a blocked request

::::steps

### Open the request

Select a blocked request in Traffic, and open it in WAF Lab. It names the likely product from headers, cookies, block pages and behavior, with a confidence level.

### Add a baseline

Add a similar request that is not blocked. WAF Lab records what a normal, a blocked, a challenged and a rate-limited answer look like, so that they are not confused.

### Read what triggers the block

WAF Lab shrinks the request step by step to the smallest part that is still blocked. Often it is a single word.

### Approve the variations

It tries [transforms](/docs/reference/transforms/) one at a time, or a small set that you approved, and records each result. You see each request before it is sent.

### Check the app itself

If a variation passes, use the matching check of the [web pack](/docs/packs/web/). "The firewall let it through" is not "the app is vulnerable". Only the second can become a finding.

:::result

An explanation of the gap in the rule, with a suggested fix for the defender.

:::

::::

## Why a variation can pass

The firewall and the app may each read the same input differently. WAF Lab shows how, for encoding, case, spaces, repeated parameters, content type, body format and protocol version.

## The library of inputs

WAF Lab combines maintained public collections with transforms. Each entry names its source, license, kind of weakness, context and risk. You can add your own collections and notes for a target.

Entries with high risk are hidden until you turn them on for the project.

## Limits

- It obeys the rate, headers and banned tests of the scope.
- It does not change its address to avoid a block, solve CAPTCHAs or get around account bans.
- It stops when it sees a lockout or a service in trouble.

## For defenders

A firewall buys time. The fix belongs in the app. If WAF Lab finds a gap, tighten the rule today, and correct the code behind it as soon as you can.
