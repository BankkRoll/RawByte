---
title: Browser workspace
description: Control a separate test browser, see what each click causes, trace input through a page, and build a proof page.
section: Workbench
order: 5
group: Record
nav: Browser
---

The browser workspace runs a real browser from the Chromium family inside your project. It links what you do on a page with the traffic, storage and messages that follow.

## Open a page

1. Choose **Open target browser**.
2. Choose an [identity](/docs/workbench/identities/), if you want to be signed in as a test account. Each identity has its own profile.
3. Enter the address. You can also set the device size, language and location.

The profile has none of your own logins, extensions or history. It is still a real browser that runs the target's code, so keep it updated and do not sign in to private accounts in it.

## See cause and effect

The timeline below the page lists each click, input and page change. Open an entry to see the requests, storage changes and console messages that it caused. If Rawbyte knows the link only from the time, it marks the link as likely.

The right side shows cookies, local storage, service workers, frames and messages between windows. Secrets are hidden until you reveal them, and you can change most values.

## Follow input through a page

Some script problems never reach the server. To find them:

1. Choose to trace an input and pick a field, a part of the address or a message.
2. Rawbyte puts in a unique, harmless marker.
3. It follows the marker through the scripts and shows where it ends: in text, an attribute, a script, an address or a style.

Steps that cannot be proven are marked. A marker that arrives in a dangerous place is a lead. It becomes proof when a harmless script really runs.

You can also search and format the scripts of a page and set breakpoints. The script that the server sent is not changed.

## Record evidence

Choose **Take screenshot** for a page or one element. Choose **Record browser** to save your steps. You can turn a recording into a [flow](/docs/workbench/flows/), or attach it to a finding. Screenshots get a content hash when they are taken, and personal data can be covered on a copy.

## Build a proof page

For these problems, Rawbyte builds a small page that demonstrates the effect:

| Problem                    | The page shows                                           |
| -------------------------- | -------------------------------------------------------- |
| Clickjacking               | A sensitive action inside a frame                        |
| Cross-site request forgery | A form on another site that changes a test account       |
| Open cross-origin rules    | A foreign page that reads private data                   |
| Unsafe message handlers    | A foreign page that sends a message and causes an action |

The page is served from your own computer. Use it with your own test accounts only.

## When an agent uses the browser

A colored border and a label show that the agent controls the page. As soon as you click or type, you have control again. Opening a page and clicking count as sending, so they follow the [decision table](/docs/concepts/permissions-and-approvals/#the-decision-table).

## When something goes wrong

| What you see                         | What to do                                                                      |
| ------------------------------------ | ------------------------------------------------------------------------------- |
| No browser opens                     | Look under **Settings**, then **Browser**, whether one is installed and found   |
| The page shows a certificate warning | [Install the certificate](/docs/start/certificate-setup/)                       |
| Parts of the page are missing        | They may come from a host that a rule blocks. Search for the request in Traffic |
| You are signed out all the time      | Two tests may share one account. Use an identity for each                       |
