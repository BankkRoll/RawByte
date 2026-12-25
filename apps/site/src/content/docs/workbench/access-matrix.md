---
title: Access matrix
description: Repeat requests as every test account, compare real access with expected access, and turn mismatches into leads.
section: Workbench
order: 4
group: Test by hand
---

The access matrix answers one question for many requests at once: who can reach this, and should they? You find it as a tab in **Identities**.

## The grid

Rows are requests, columns are identities, and each cell compares two things: the access you expect and the access that was observed.

| Request           | Admin   | Member  | Other tenant          | No account |
| ----------------- | ------- | ------- | --------------------- | ---------- |
| Read order 1007   | Allowed | Allowed | **Allowed, mismatch** | Denied     |
| Delete order 1007 | Allowed | Denied  | Denied                | Denied     |

This table is an invented example. The mismatch in the first row is worth a closer look.

A cell says **Allowed**, **Denied**, **Different**, **Error**, **Unknown** or **Skipped**. "Different" means that the server answered, but with other content.

## Run it

1. Select requests in [Traffic](/docs/workbench/traffic/), or use a collection.
2. Choose the [identities](/docs/workbench/identities/), including no account.
3. State who should have access. Rawbyte suggests this from the roles, but you decide.
4. Choose **Run access matrix**. Rows that may change data carry a mark and stay unchecked until you approve them.
5. Show only the mismatches, and open each one.

The details show both answers side by side, the differences that were ignored, the owner of the object and the result of the session check. Choose **Recheck** to repeat one cell.

## How it avoids false results

- **Same status, different content.** A `200` with an empty list is not a leak. The matrix compares the content.
- **Expired sessions.** A logged-out account looks like a refused one. Sessions are checked before and after, and cookies are never mixed between accounts.
- **Noise.** Times and tokens change with every answer. They are ignored, and each ignored field is listed.
- **Order of requests.** If one row deletes an object, the next cannot read it. Put rows that change data at the end, use test data, and add a flow that cleans up.

Some data is public on purpose. Mark such a mismatch as accepted, with a reason, and it does not come back.

## From a mismatch to a finding

The matrix creates leads only. Each one contains the baseline, the tested answer and the proof that the session was valid. Go on in [Findings](/docs/workbench/findings/).

**Export matrix** saves the grid for a report. It is good evidence of what was tested, also when nothing was found.

## Practice

The `access` lab has two companies and several roles, and [Your first test](/docs/start/first-test/) uses the matrix step by step.

## When something goes wrong

| What you see            | What to do                                                                                                 |
| ----------------------- | ---------------------------------------------------------------------------------------------------------- |
| Everything is denied    | A session has expired, or the requests carry the token of another account in a place that was not replaced |
| Everything is different | The answers contain something that changes each time. Ignore that field                                    |
| A row was skipped       | It may change data and was not approved, or the scope does not allow it                                    |
| Many errors             | The target may be limiting you. Lower the rate in [Scope](/docs/workbench/scope/)                          |
