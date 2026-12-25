---
title: WAF Lab
description: Find out why a firewall blocked a request, whether the weakness behind it can still be reached, and how to close the gap.
section: Packs
order: 8
---

A web application firewall (WAF) blocks requests that look like attacks. It can hide a weakness without fixing it. WAF Lab explains why one chosen request was blocked, and whether the app behind the firewall is really safe.

Use it only if the owner agreed to tests of the firewall.

## How it works

1. **Identify.** It names the likely product from headers, cookies, block pages and behavior, with a confidence level.
2. **Baseline.** It records what a normal, a blocked, a challenged and a rate-limited answer look like, so that they are not confused.
3. **Isolate.** It shrinks the request step by step to the smallest part that triggers the block.
4. **Model.** It shows how the firewall and the app may each read the same input: encoding, case, spaces, repeated parameters, content type, body format and protocol version.
5. **Vary.** It tries transforms one at a time, or a small set that you approved, and records each result.
6. **Confirm.** It separates "the firewall let it through" from "the app is vulnerable". Only the second can become a finding.
7. **Explain.** It describes the gap in the rule and suggests a fix for the defender.

## Try it

1. Select a blocked request in Traffic, and open it in WAF Lab.
2. Add a similar request that is not blocked, as the baseline.
3. Read the smallest part that triggers the block. Often it is a single word.
4. Approve the variations. You see each request before it is sent.
5. If one passes, check the app itself with the matching check of the [web pack](/docs/packs/web/).

## The library of inputs

WAF Lab combines maintained public collections with [transforms](/docs/reference/transforms/). Each entry names its source, license, kind of weakness, context and risk. You can add your own collections and notes for a target. Entries with high risk are hidden until you turn them on for the project.

## What it does not do

- It obeys the rate, headers and banned tests of the scope.
- It does not change its address to avoid a block, solve CAPTCHAs or get around account bans.
- It stops when it sees a lockout or a service in trouble.

## For defenders

A firewall buys time. The fix belongs in the app. If WAF Lab finds a gap, tighten the rule today, and correct the code behind it as soon as you can.
