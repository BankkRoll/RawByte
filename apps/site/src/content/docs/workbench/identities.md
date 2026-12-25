---
title: Identities
description: Add test accounts, record their login, check and refresh sessions, and note which account owns which object.
section: Workbench
order: 3
group: Test by hand
---

Here you store your test accounts, so that every tool can act as one of them. Why you need several is explained in [Identities](/docs/concepts/identities/) under Concepts.

## Add an account

Choose **Add identity**, give it a short name such as `member` or `admin`, and set its role and tenant. Then choose where its credentials come from:

| Way                                     | Best for                              |
| --------------------------------------- | ------------------------------------- |
| Record a login in the browser           | Most web apps                         |
| Choose a [flow](/docs/workbench/flows/) | A login with several steps            |
| Paste values                            | API keys and tokens                   |
| Take them from a request                | An account that you are already using |

Cookies, bearer tokens, API keys, OAuth, client certificates and form tokens are supported. For accounts with a second factor, store the secret of the one-time code. Use this for test accounts only.

All secrets go into the keychain of your system. The list shows hidden labels. If you reveal a value, it hides itself again after 30 seconds.

## Prove that the login works

Every login needs one positive proof, for example:

- the profile page contains the name of the account
- `/api/me` answers with the right user number
- a certain status that only a signed-in user gets

Choose **Test login**. The list shows the state of each session, when it expires, and when it was checked last.

> [!NOTE]
> Do not use "the page does not show the login form" as proof. Many apps answer with an empty page when a session is over.

## Keep the session alive

When a session expires, Rawbyte repeats the login, one time at once for each account. After a set number of failures it stops, so that it does not lock the account. **Refresh session** does it by hand.

Form tokens against cross-site requests are taken from pages, headers, cookies or JSON and are kept with the right session.

## Note who owns what

Rawbyte suggests owners from the traffic: if the account `mia` created order 1007, the order probably belongs to her. Confirm the suggestion or correct it. The access matrix and the checks for object access use only confirmed owners as proof.

## Use an identity

- In [Replay](/docs/workbench/replay/), choose it above the request.
- In the [browser](/docs/workbench/browser/), open a page as this account.
- In the [access matrix](/docs/workbench/access-matrix/), compare several at once.
- In a request, use a label such as `{{member.token}}`.

Search with `identity:member` to see everything that one account did.

## When the work ends

Clear the sessions, and delete the identities. This removes their secrets from the keychain. Ask the owner of the system to delete the test accounts, or change their passwords.

## When something goes wrong

| What you see                        | What to do                                                                                          |
| ----------------------------------- | --------------------------------------------------------------------------------------------------- |
| The login test fails                | Open the response of the check. The login may have worked while the check looks for the wrong thing |
| The login works once and then fails | A one-time value was recorded as fixed. Take it from the page in each run                           |
| The refresh stopped                 | The app refuses the login, or the account is locked. Test it in the browser first                   |
| Two accounts disturb each other     | They share a session. Give each its own login                                                       |
