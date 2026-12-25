---
title: Your first test
description: "A complete first test on a practice app: scope, capture, Replay, a second account, and a confirmed finding with a report."
section: Start
order: 8
---

Find a real access problem in a small notes app, and prove it. The app runs on your own computer, so you need no permission from anyone.

:::facts

- **You need** Rawbyte with [HTTPS capture](/docs/start/certificate-setup/) set up, and [Rust with the source code](/docs/project/build-from-source/), which contains the practice app
- **You get** One confirmed finding and its report
- **Instead** Use an app of your own, with its address and two of its accounts, in the same steps

:::

::::steps

## Start the practice app

Run this in the folder of the source code:

```bash
cargo run -p rawbyte-lab-access -- --mode vulnerable --port 0
```

:::result

One line with an address, such as `http://127.0.0.1:50123`. Your port differs. Use yours in every step.

:::

## Allow only this app

1. Choose **New project** and name it `Access lab`.
2. Open **Scope**, choose **Add to scope** and enter the address:

```text scope
http://127.0.0.1:50123
```

3. Choose **Test a URL**, try both addresses below, and save the scope. Nothing is sent.

| Rule                     | URL                      | Answer  |
| ------------------------ | ------------------------ | ------- |
| `http://127.0.0.1:50123` | `http://127.0.0.1:50123` | Allowed |
| `http://127.0.0.1:50123` | `https://example.com`    | Blocked |

Your own computer is a [special address](/docs/concepts/scope-and-gate/#special-addresses). Only a rule that names it opens it.

## Record a request

1. Choose **Start proxy**, then **Open target browser**.
2. Open the address of the app and sign in as Mia, with `mia@acme.test` and `lab-mia`.
3. In the same browser, open the address again, followed by `/api/notes/1`. This is Mia's own note.
4. Go to **Traffic** and filter for it:

```text query
path~notes status:200
```

:::result

One request for `/api/notes/1`. Its answer contains `"owner":2`, which is Mia.

:::

## Ask for somebody else's note

Note 2 belongs to Max, who works at the same company. The app should refuse it to Mia.

1. Select the request and press [[Mod+R]] for **Send to Replay**.
2. Change the number in the first line from `1` to `2`.
3. Choose **Send**.

:::pair Mia asks | The app answers

```http
GET /api/notes/2 HTTP/1.1
Host: 127.0.0.1:50123
```

```json
{
  "body": "RAWBYTE-NOTE-MAX",
  "id": 2,
  "owner": 3,
  "shared": false,
  "title": "Max's plan"
}
```

:::

This is a **lead**. Something looks wrong, and nothing is proven yet.

## Rule out a harmless reason

Perhaps everybody may read every note. Ask for note 3 in the same way.

Mia does not own note 3 either, and it opens too. But it has `"shared": true`, and note 2 has not. The app knows the difference between shared and private, and does not check it.

## Prove it with two accounts

1. Open **Identities**, choose **Add identity**, and record Mia's login in the browser.
2. Add Max the same way, with `max@acme.test` and `lab-max`.
3. Give both the role `member`, and note that Max owns note 2.
4. Choose **Test login** for each.
5. Select the request for note 2 and run the access matrix with Mia, Max and no account. Only Max should have access.

:::result

A mismatch for Mia. The matrix compares the content too, so it shows that she received Max's note and not an empty answer.

:::

## Turn it into a finding

1. Open the mismatch and press [[Mod+E]] for **Save as evidence**.
2. Choose **New finding** and state the claim: "A member can read private notes of other members by changing the note number."
3. Add the impact, the address and a fix, such as "Check the owner of the note on the server".
4. Reproduce it. Rawbyte repeats the steps with a new session.
5. Read the evidence once more, then choose **Confirm finding**.

If nobody else reviewed it, the finding and its report say **self-reviewed**.

## Export the report

Choose **Export findings**, then Markdown. The preview shows which secrets are removed. Read the whole report before you create the file, as you would for a client.

## Check the fix

Stop the app with [[Ctrl+C]] and start its fixed version on the same port, here `50123`:

```bash
cargo run -p rawbyte-lab-access -- --mode fixed --port 50123
```

Run the retest of your finding.

:::result

An error for Mia instead of the note. The retest records that the fix holds, and the original proof stays.

:::

::::

## When something goes wrong

| What you see                            | What to do                                                                                |
| --------------------------------------- | ----------------------------------------------------------------------------------------- |
| **Blocked by scope**                    | The port in the rule is not the port of the app. `--port 0` takes a new one at each start |
| No traffic arrives                      | You may be using your everyday browser. Choose **Open target browser**                    |
| The answer is an error about signing in | The app was restarted, which ends all sessions. Sign in again                             |
| No connection                           | The app is not running, or **Stop** was pressed                                           |

## Next

- Look for the other weaknesses. The app has 19 in total.
- Let an [agent](/docs/concepts/working-with-an-agent/) try the same app in **Ask** mode.
- Read [Authorized use](/docs/start/authorized-use/) before you test something real.
