---
title: Fuzz
description: Send many controlled variations of a request, group the answers, and stop before the target suffers.
section: Workbench
order: 5
group: Test by hand
---

Fuzzing means sending many variations of one request to find inputs that are handled differently. Fuzz builds the variations, keeps to your limits and groups the answers, so that you look at a few groups instead of thousands of rows.

## Set up a run

1. Select a request and press `Ctrl+I`, or `Cmd+I` on macOS.
2. **Mark positions**, by hand or by type, such as every JSON value or every path segment. Each position has a number and a color.
3. **Choose values** for each position: a list, a range, dates, a generator, words learned from the target, or a script.
4. **Add transforms**, for example URL encoding or a signature.
5. **Choose a mode**:

| Mode        | With two positions                                          |
| ----------- | ----------------------------------------------------------- |
| Single      | One position changes at a time, the others keep their value |
| Parallel    | Both get the same value                                     |
| Paired      | First with first, second with second                        |
| Combination | Every value with every other                                |
| Race        | The same request several times at the same moment           |

6. **Look at the preview.** It shows the first 20 requests, their total number and the expected time.

Combinations grow fast. Three positions with 100 values each make 1,000,000 requests. At the default of 5 per second for one host, that takes more than two days. Rawbyte warns you about large numbers.

## Calibrate, then start

Choose **Calibrate** first. Fuzz sends a few normal and a few random values to learn what an ordinary answer looks like. This matters for servers that answer every address with status 200.

Then choose **Start fuzzing**. You can pause and resume at any time. A resumed run neither repeats nor skips a value.

## Read the results

Fuzz groups the answers by similarity while they arrive. A thousand results become a handful of groups, and the small ones deserve a look. Each unusual answer tells you why it stands out.

You can also:

- match by status, text, length, time or a script
- extract a value from each answer into its own column, and sort by it
- open any answer in the [inspector](/docs/workbench/inspector/), or send it to [Replay](/docs/workbench/replay/)

An unusual answer is a [lead](/docs/concepts/evidence-and-findings/), not a finding.

## It stops before it does harm

A run pauses when errors increase, when the target answers with rate limits, when an account may be locked, or when answers become slow. The message names the rule that caused it. The limits of the scope apply in any case, and a program can ban fuzzing completely.

If a session expires, Fuzz refreshes it and repeats the value, so that an expired session does not look like a result.

## Reuse a run

Save a run as a template. Rawbyte removes targets and secrets, so you can share it.

## When something goes wrong

| What you see              | What to do                                                                                 |
| ------------------------- | ------------------------------------------------------------------------------------------ |
| All answers are the same  | The position may not reach the app, or a firewall answers. Compare with a normal request   |
| All answers are different | Something changes each time, such as a date. Ignore it in the grouping                     |
| The run pauses at once    | The target limits you. Lower the rate and calibrate again                                  |
| It is very slow           | Look at the expected time in the preview. Use fewer values, not a higher rate than allowed |
