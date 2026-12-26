---
title: Host a callback listener
description: Run your own listener for DNS, HTTP, HTTPS and SMTP, connect it to Rawbyte, keep it safe, and remove it again.
section: Guides
order: 7
---

Some weaknesses show themselves only when the target contacts another server. For that you need a listener with a public address. [Callbacks](/docs/workbench/callbacks/) describes how to use it.

:::diagram callbacks

The listener stands on your server, where the target can reach it.

:::

A callback can contain internal names, addresses and data of your target. The Rawbyte project runs no shared listener, so this data goes only to a machine that you control.

:::facts

- **Server** A small Linux server with a public IP address, on which you may receive such traffic. Ask its provider if security testing is allowed
- **Domain** A domain, or a subdomain, that you use for nothing else
- **Program** Docker, or the listener program from the [release page](https://github.com/BankkRoll/RawByte/releases)

:::

::::steps

## Prepare DNS

The listener has to answer for its own domain. For the domain `cb.example.com`, add two records where you manage `example.com`:

| Name                | Type | Value                      |
| ------------------- | ---- | -------------------------- |
| `ns.cb.example.com` | A    | The address of your server |
| `cb.example.com`    | NS   | `ns.cb.example.com`        |

Changes to DNS can take some hours to arrive everywhere.

## Open the ports

| Port | Protocol    | For   |
| ---- | ----------- | ----- |
| 53   | UDP and TCP | DNS   |
| 80   | TCP         | HTTP  |
| 443  | TCP         | HTTPS |
| 25   | TCP         | SMTP  |

Leave out what you do not need. Some providers block port 25. Port 53 is often in use by the system's own name service, which you then have to move or turn off.

## Start the listener

Open **Callbacks** in Rawbyte. The listener setup shows one command for your server, with the domain and a pairing code. Run it on the server.

The listener runs without root rights and stores little data.

## Pair it

Rawbyte and the listener show the same short code. Compare it, then confirm. From then on both sides prove their identity at each connection, and events travel encrypted.

## Test it

Choose **Test listener**. Rawbyte creates a marker, contacts it with each protocol and waits for the events.

:::result

One event for every protocol.

:::

You can also test it by hand from another computer. Choose **Create marker**, copy its address and look it up:

```bash
nslookup marker.cb.example.com
```

The event appears in Rawbyte within a few seconds.

::::

## Keep it safe

The listener is open to the whole internet, so expect visits from scanners. It has limits for size, speed and connections. It is not an open DNS resolver, and it does not pass on mail.

- Use the server for nothing else.
- Install system updates and new versions of the listener.
- Allow remote sign-in only with keys, and only from your address if you can.
- Keep the retention short. Events can contain private data of a target.

## Update and back up

Start the new version with the same settings. Its identity stays, so you do not pair again.

Rawbyte fetches the events and stores them in your project. The server needs no backup of its own if you can set it up again.

## Remove it

1. Remove the listener in Rawbyte.
2. Stop and delete it on the server.
3. Delete the two DNS records. A record that points to a server you gave back can be misused.

## When something goes wrong

| What you see                      | What to do                                                |
| --------------------------------- | --------------------------------------------------------- |
| No DNS event                      | Check the NS record, and that port 53 is open for UDP     |
| DNS works, HTTP does not          | Another program may use port 80 or 443 on the server      |
| HTTPS reports a certificate error | The certificate needs a working DNS setup first           |
| No SMTP event                     | The provider may block port 25                            |
| Rawbyte cannot reach the listener | Check the firewall, and compare the time on both machines |
