---
title: Findings and reports
description: Turn a lead into a confirmed finding, review it, export a report without secrets, and test again after the fix.
section: Workbench
order: 3
group: Judge
nav: Findings
---

Findings is where a lead becomes a proven problem, and a proven problem becomes a report. [Evidence and findings](/docs/concepts/evidence-and-findings/) has the reasons behind the process.

## Write it down

1. Select the exchange that shows the problem and choose **Save as evidence**.
2. Choose **New finding**.
3. Write the claim in one sentence: who can do what, and where. "A member can read invoices of other companies by changing the number in `/api/invoices`."
4. Add the impact, the conditions, the affected assets, the weakness type and a severity vector.
5. Suggest a fix, if you know one.

Rawbyte writes the steps to reproduce from Replay or a flow, with labels in place of secrets.

## Prove it

Run the reproduction. Rawbyte repeats the saved steps with a new session and a new connection. If it fails, the finding stays a lead, and the result tells you which step was different.

## Have it reviewed

Choose **Request review**. A reviewer gets the evidence and tries to find another explanation. Reviewers can be colleagues or models. Whoever created the finding has no vote, and reviewers do not see each other's votes.

If you work alone, you can skip this step. Look for a harmless explanation yourself before you confirm.

## Confirm it

The checklist shows the evidence, the clean replay, the reviews and the scope.

:::facts

- **Confirm finding** Needs evidence, a clean replay and a target in scope. Only a person can press it
- **Self-reviewed** Marks a finding that only you checked. The mark is also in every report, so that a reader knows that nobody else looked at it
- **Rejected** A lead that you reject needs a reason. It then does not come back with the next scan

:::

## Join duplicates

Rawbyte suggests findings with the same endpoint and cause for merging, and says why. One missing check in a shared function is one finding with many places, not forty findings.

## Export a report

1. Choose **Export findings**.
2. Choose a template and a format. You can use your own logo and text in the templates.
3. Read the preview. It shows each secret and each piece of personal data that is removed.
4. Read the whole report once more, then create the file.

| Format    | For                                 |
| --------- | ----------------------------------- |
| Markdown  | Bug bounty forms and issue trackers |
| HTML, PDF | Clients                             |
| SARIF     | Code scanning tools                 |
| JSON      | Your own programs                   |

> [!WARNING]
> Automatic removal helps, but it cannot recognize everything. A name in a screenshot or a customer number stays, unless you remove it.

Rawbyte does not send reports to anyone. You submit them yourself.

## Test again after the fix

Run the retest when the fix is in place. It repeats the proof and records the date and the result. Earlier results and the original proof stay. Keep the test accounts until then.

Check the neighbors as well: the same mistake is often in another endpoint.
