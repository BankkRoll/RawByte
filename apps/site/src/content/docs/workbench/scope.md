---
title: Scope
description: Enter targets, exclusions, limits, hours and required headers, test a URL, import a program's scope, and stop all traffic.
section: Workbench
order: 2
---

The scope tells Rawbyte what it may contact. Set it before anything else, because no tool can send a request without it. The ideas behind it are in [Scope and the gate](/docs/concepts/scope-and-gate/).

## Enter the targets

1. Open **Scope** and choose **Add to scope**.
2. Write one rule in each line:

```text scope
*.example.com
https://api.example.net/v2
```

3. Choose **Exclude from scope** for everything that you must not touch:

```text scope
pay.example.com
```

4. Add the source of each rule, such as the page of the program, as a note.
5. Save. If the change makes the scope wider, Rawbyte shows exactly what becomes reachable, in a window of the system. Nothing changes before you confirm it there.

An exclusion always wins, no matter how the inclusion is written. [Scope rule syntax](/docs/reference/scope-rules/) has every form.

## When an agent asks for a change

An agent or a connected program may ask for a wider scope, for example when a login page is on another host. You see each rule that would be added or removed, and a warning if it covers many names, a private network or a shared service.

Check that your permission covers the new target before you confirm. By allowing it, you state that it does. There is no "allow all" for scope changes.

## Import a scope

Choose **Import scope** to read a HackerOne program, a file or pasted text. The review separates three groups:

- **Added** entries are new.
- **Changed** entries differ from what you have.
- **Unclear** entries could not be read with certainty. You decide about each one alone, and cannot accept them together.

Compare the result with the program's own page. Programs describe exceptions in sentences, and no import understands all of them.

## Test a URL

Enter an address in the field at the bottom, or choose **Test a URL**. You see whether it is allowed, which rule decides, and every check on the way. Nothing is sent.

Try at least one address that must be allowed and one that must be blocked. It takes a minute, and it finds typing mistakes.

## Set the limits

| Setting                   | Use it for                                                               |
| ------------------------- | ------------------------------------------------------------------------ |
| Rate and requests at once | The limit of the program. The default is 5 per second and host           |
| Total number of requests  | A budget for the whole project                                           |
| Testing hours             | Windows such as weekdays from 22:00 to 05:00, in the program's time zone |
| End date                  | The last day of your permission                                          |
| Required headers          | A header that identifies you, such as `X-Bug-Bounty`                     |
| Banned tests              | Kinds of work that the program forbids, such as fuzzing or load tests    |

The badge in the top bar shows how many targets are in scope and how much time is left. It turns amber one day before the end, and red afterwards.

## Stop everything

Press **Stop** in the top bar, or use its [shortcut](/docs/reference/keyboard-shortcuts/). All connections to targets close at once, whoever opened them. A summary shows what was running.

Traffic stays off until a person resumes it, also after a restart. An agent may stop traffic, and it can only ask to resume.

## Your own browsing

While you test, your browser also opens other websites. Such traffic may leave the scope, stays encrypted from end to end, and appears dimmed in **Traffic** with the facts of the connection only. You can turn off these rows. No other tool has this right. [Your own browsing](/docs/concepts/scope-and-gate/#your-own-browsing) has the details.

## When something goes wrong

| What you see                                    | What to do                                                                                        |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `example.com` works, `www.example.com` does not | A name covers only itself. Add `*.example.com` for the names below it                             |
| A lab on this computer is blocked               | Add its address, such as `127.0.0.1`. Special addresses need their own rule                       |
| A name in scope is blocked                      | It leads to a private address. Check whether you may test that network, then add it               |
| Everything is blocked                           | The scope has expired, the hours are over, or **Stop** is active. **Test a URL** names the reason |
