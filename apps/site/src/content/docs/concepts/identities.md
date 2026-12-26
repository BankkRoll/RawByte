---
title: Identities
description: What an identity is in Rawbyte, why access tests need several test accounts, and how sessions and ownership are tracked.
section: Concepts
order: 6
---

An **identity** is one test account with everything needed to act as it: a name, a role, a tenant and its secrets. A **tenant** is a customer or an organization inside a shared app.

Most serious access problems are invisible with a single account, because they let one user read the data of another. To add identities, see [Identities](/docs/workbench/identities/) in the workbench.

## A useful set of accounts

- two ordinary accounts in the same tenant
- one account in another tenant
- one account with a higher role
- no account at all, which is an identity too, because anonymous access is worth testing

Create them yourself, or ask the owner of the system for them. Never use the account of a real person.

Give identities short names. They appear in labels such as `{{admin.token}}`, in queries such as `identity:admin`, and in reports.

## Sessions

An expired session makes every request look like "access denied". Rawbyte avoids this mistake in three ways:

:::facts

- **A check** Each login has one that proves it worked, such as a field on the profile page
- **Early detection** A logged-out session is noticed before results are counted, even if the server answers with status 200
- **A refresh** Rawbyte repeats the recorded login, once at a time. After several failures it stops and tells you, so that it does not lock the account

:::

An identity can use cookies, bearer tokens, API keys, OAuth, client certificates, form tokens and one-time codes from the test account's own secret.

## Who owns what

Rawbyte suggests which identity owns which object, such as an order number, from the traffic that it saw. You confirm it. Only confirmed ownership can support a finding.

A test can then swap in an object that really belongs to someone else instead of a random number. That is the difference between "the server answered" and "the wrong person got the data".

## Expected access

For each request, you can state who should have access. Until you do, Rawbyte shows it as unknown. The [access matrix](/docs/workbench/access-matrix/) then compares what you expect with what happened.

## Limits for agents

An agent works as one identity. Using another one counts as a separate situation in the [decision table](/docs/concepts/permissions-and-approvals/#the-decision-table). The agent sees names, roles and session states, and never the secrets.
