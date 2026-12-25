---
title: Your first test
description: "A complete first test on a practice app: scope, capture, Replay, a second account, and a confirmed finding with a report."
section: Start
order: 8
---

In this guide you find a real access problem in a practice app and turn it into a confirmed finding. You need no permission from anyone, because the practice app runs on your own computer.

The practice app is part of the source code of Rawbyte and not of the installed program, so this guide needs [Rust and the source code](/docs/project/build-from-source/). If you would rather start with an app of your own, use its address and accounts in the same steps.

The app is the `access` lab: a small notes app with two companies and several users, made vulnerable on purpose.

## 1. Start the lab

Follow [Practice labs](/docs/project/practice-labs/) to start the `access` lab in vulnerable mode. It prints its address, for example `http://127.0.0.1:50123`. Your port will differ, so use yours in every step.

## 2. Create a project and its scope

1. Choose **New project**, enter a name such as `Access lab`, and choose a folder.
2. Open **Scope** and choose **Add to scope**.
3. Enter the address of the lab as the only target:

```text scope
http://127.0.0.1:50123
```

4. Test two addresses with **Test a URL**: the lab, which must be allowed, and `https://example.com`, which must be blocked. Nothing is sent.
5. Save the scope.

Your own machine is a special address. A rule has to name it on purpose, which you just did. [Scope and the gate](/docs/concepts/scope-and-gate/) explains why.

## 3. Capture a login

1. Choose **Start proxy**, then **Open target browser**.
2. Open the address of the lab and sign in as Mia, with `mia@acme.test` and `lab-mia`.
3. In the same browser, open the address of the lab followed by `/api/notes/1`. This is Mia's own note.
4. Go to **Traffic** and look for the request:

| Query                   | Finds                                 |
| ----------------------- | ------------------------------------- |
| `path~notes status:200` | Requests for notes that were answered |

Select the request. You see what the browser sent on one side and the answer on the other. The answer contains `"owner":2`, which is Mia.

## 4. Ask for somebody else's note

Note 2 belongs to Max, another user of the same company. The app should not show it to Mia.

1. Choose **Send to Replay**.
2. Change `/api/notes/1` to `/api/notes/2` in the first line.
3. Choose **Send**.

The answer is a private note with `"owner":3` and the title `Max's plan`. That is a **lead**: something looks wrong. It is not a finding yet.

## 5. Rule out the harmless explanation

Perhaps every note is visible to everyone on purpose. Try note 3. Mia does not own it either, and it opens too, but it has `"shared":true`. The app has a way to share notes, and note 2 does not use it. So the difference matters.

This comparison is the control. A report without one is easy to dismiss.

## 6. Prove it with two accounts

1. Open **Identities** and choose **Add identity**. Add Mia, and record her login in the browser.
2. Add Max the same way, with `max@acme.test` and `lab-max`.
3. Give both the role `member`, and note that Max owns note 2.
4. Choose **Test login** for each. Both must be shown as working.
5. Select the request for note 2, and run the access matrix with Mia, Max and no account. State who should have access: only Max.

The matrix shows a mismatch for Mia. It compared the content too, so you know that she received Max's real note, and not an empty answer.

## 7. Make it a finding

1. Open the mismatch, and choose **Save as evidence**.
2. Choose **New finding** and write the claim in one sentence: "A member can read private notes of other members by changing the note number."
3. Add the impact, the affected address and a suggested fix, such as "Check the owner of the note on the server".
4. Reproduce it. Rawbyte repeats the saved steps with a new session.
5. Read the evidence once more, and look for a harmless explanation. Then choose **Confirm finding**. If nobody else reviewed it, the finding is marked as **self-reviewed**, also in the report.

## 8. Export the report

Choose **Export findings** and the format Markdown. The preview shows which secrets are removed. Read the whole report before you create the file, as you would for a real client.

## 9. Check the fix

Stop the lab and start it again with `--mode fixed` on the same port. Run the retest of your finding. Mia now receives an error, and the retest records that the fix holds. The original proof stays.

## When something goes wrong

| What you see                            | What to do                                                                                 |
| --------------------------------------- | ------------------------------------------------------------------------------------------ |
| **Blocked by scope**                    | The port in the rule is not the port of the lab. The lab chooses a new one with `--port 0` |
| No traffic arrives                      | You may be using your everyday browser. Choose **Open target browser**                     |
| The answer is an error about signing in | The lab was restarted, which ends all sessions. Sign in again                              |
| No connection                           | The lab is not running, or **Stop** was pressed                                            |

## Next steps

- Look at the other weaknesses in the lab. There are 19.
- Read [Working with an agent](/docs/concepts/working-with-an-agent/), and let an agent try the same lab in **Ask** mode.
- Before you test something real, read [Authorized use](/docs/start/authorized-use/).
