---
title: Scan in CI
description: Run Rawbyte checks in a build pipeline, compare with a baseline, fail only on new issues, and keep secrets safe.
section: Guides
order: 9
---

A pipeline can check a test environment after each change, and tell you only what is new. This works in GitHub Actions, GitLab CI and other systems.

:::facts

- **You need** A test environment with invented data that the pipeline may scan, and a test account in it
- **The program** The container image or the command line of Rawbyte
- **You get** A report in each run, and a job that fails only on new results

:::

> [!WARNING]
> Never point a pipeline at a production system. It runs without anyone watching.

::::steps

## Prepare the project on your computer

1. Create a project with a narrow scope: only the host of the test environment.
2. Add the test account as an [identity](/docs/workbench/identities/), with a check that proves its login.
3. Create a [scan policy](/docs/workbench/scanner/). Start with passive and low-risk checks, and set a request budget.
4. Run the scan by hand until it finishes without surprises.
5. Look at each result. Fix it, or mark it as a false positive with a reason.

## Save a baseline

The baseline is the list of known results. The pipeline compares with it and reports only what is new.

Put the baseline, the scope and the policy into the repository of your app. They are text files, so changes to them are reviewed like code.

## Decide what may happen without you

Nobody can answer a confirmation in a pipeline. An approval policy lists the actions that are allowed. Everything that it does not name is refused, with a clear error and without waiting.

A policy can never widen the scope, raise a limit or delete data for good.

## Store the secrets

- Keep the password of the test account in the secret store of the CI system.
- Pass it through standard input. Never write it as an argument, because other programs can read arguments.
- Do not give the job secrets when it runs for a pull request from outside.

## Add the job

In every CI system, the job does the same:

1. check out the repository
2. start or deploy the test environment
3. run the scan with the scope, policy and baseline
4. upload the report
5. pass or fail by the exit code

Pin the container image to a version or a digest, so that a new release does not change your results without a decision. Give the job the fewest rights that work. Uploading results to GitHub code scanning, for example, needs `security-events: write` and no more.

The [command line](/docs/workbench/command-line/) prints the exact options with its help, and ready examples for GitHub Actions and GitLab CI are part of the source code.

## Test the job

Point it at a [practice lab](/docs/project/practice-labs/) from the source code in vulnerable mode.

:::result

A failed job. If it passes, it does not check what you think.

:::

::::

## Read the result

| Format              | For                                            |
| ------------------- | ---------------------------------------------- |
| SARIF               | Code scanning views, such as the one of GitHub |
| JUnit               | The test view of most CI systems               |
| JSON and JSON Lines | Your own scripts                               |

The output goes to standard output, and messages go to standard error. A script can therefore read the result safely.

A green scan means that the chosen checks found nothing new. It does not replace a test by a person.

## Keep it useful

- **Fail on new results only.** A job that is always red is soon ignored.
- **Renew the baseline on purpose**, in its own change, with a reason for each accepted result.
- **Watch the budget.** A scan that ends because of its budget did not check everything, and the report says so.
