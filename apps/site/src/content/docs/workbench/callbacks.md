---
title: Callbacks
description: Detect weaknesses that show themselves only when the target contacts another server, and link each contact to its test.
section: Workbench
order: 3
group: Automate
---

Some weaknesses give no visible answer. The server fetches an address or sends a mail, and you see nothing. Callbacks make such contacts visible.

## Before you start

You need a listener with a public address. The Rawbyte project runs none, so that the data of your targets stays with you. [Host a callback listener](/docs/guides/self-host-callbacks/) explains the setup. Rawbyte also works with compatible listeners of others, and tells you who can see the events there.

Choose **Test listener** to check that DNS, HTTP, HTTPS and SMTP arrive.

## Find a hidden contact

1. Choose **Create marker**. Rawbyte creates a unique address that nobody can guess.
2. Put it into a request, for example where the app expects the address of a picture:

```http
POST /api/avatar HTTP/1.1
Host: api.example.com
Content-Type: application/json

{"image": "{{callback.url}}"}
```

3. Send the request.
4. Look at the events. If the target contacted the address, the event names the exact request, time and identity.

With `{{callback.url}}`, each request gets its own marker automatically. This also works in Fuzz, flows and packs.

## Read an event

| Event        | Suggests                                                     |
| ------------ | ------------------------------------------------------------ |
| DNS only     | The name was looked up. The connection may have been blocked |
| DNS and HTTP | Something fetched the address. Look at who it was            |
| SMTP         | A mail was sent to the marker                                |
| Hours later  | A nightly job, a queue or a person in the back office        |

Late events find their project after a restart, as long as the listener keeps them.

You can set a fixed response for a marker, for example a redirect, to see how the target reacts. Only safe, fixed answers are possible.

## Not every contact is proof

Mail filters, link previews and security products open links by themselves. Rawbyte labels the ones it knows, and does not delete their events. For the others, compare the source address with those of the target.

Proof of server-side request forgery has three parts: the contact came from the target's own server, your request caused it, and it works again.

Events without a known marker stay in a separate view. They never become a finding automatically.

## Scope

Your listener is not a target. It never opens the scope, and the gate does not treat Rawbyte's own listeners as targets.

## When something goes wrong

| What you see         | What to do                                                                                          |
| -------------------- | --------------------------------------------------------------------------------------------------- |
| No event at all      | Run **Test listener**. If it works, the target did not contact the address, or something blocked it |
| Only DNS events      | The target may not be allowed to connect outside. The lookup alone can still be a problem           |
| Many unknown events  | Scanners find every public server. Silence a source that keeps coming back                          |
| An event has no test | The marker is old, or was typed by hand                                                             |
