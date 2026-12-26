---
title: Coverage board
description: See which assets were tested for which weaknesses, with evidence for each cell, and find the gaps before you report.
section: Workbench
order: 2
group: Judge
nav: Coverage
---

A report shows what you found. The coverage board shows what you looked at, and what you did not.

## Read the board

Rows are assets or endpoints, and columns are kinds of weaknesses. Each cell has one state:

| State            | Meaning                              | Needs       |
| ---------------- | ------------------------------------ | ----------- |
| `not-started`    | Nobody tested it                     | Nothing     |
| `not-applicable` | The test makes no sense here         | A reason    |
| `blocked`        | It could not be tested               | A reason    |
| `tested`         | It was tested, and nothing was found | Evidence    |
| `finding`        | A problem was found                  | The finding |

Open a cell to see the method, the tester, the date and the evidence. If a state changes, the earlier one stays in its history.

> [!NOTE]
> "Tested" means that the named tests were run. It does not mean "secure". A board with no gaps can still miss a problem that nobody thought of.

## Plan with it

1. At the start, mark what does not apply, with a reason. The rest is your work list.
2. In the middle, look at the gaps instead of the findings. A quiet area may only be untested.
3. At the end, choose **Export gaps**, and add them to the report. Clients value an honest list of what was not tested.

Save the columns as a test plan if you want to use the same ones in the next project.

## Find the gaps

The list on the right orders the gaps by exposure and risk, and explains each suggestion. Select some and choose **Start selected tests**.

You can also search with the states:

| Query                               | Area     | Finds                                    |
| ----------------------------------- | -------- | ---------------------------------------- |
| `coverage:blocked`                  | Coverage | Gaps that you must explain in the report |
| `coverage:not-started path~payment` | Coverage | Payment endpoints without a test         |

## How it is filled

Finished tests update the board by themselves. A cancelled or failed run does not count as tested. You can change a cell by hand, and Rawbyte then asks for the reason or the evidence.

"Tested" without evidence is only a claim. This matters most for agents, which tend to call work complete. An agent cannot close a cell without linking what it did.
