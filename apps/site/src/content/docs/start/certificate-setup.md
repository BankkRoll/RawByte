---
title: Set up HTTPS capture
description: Install the local certificate so that Rawbyte can read HTTPS traffic, check that it works, and remove it again.
section: Start
order: 7
---

Almost all web traffic is encrypted. To show it to you, Rawbyte has to stand in the middle, and your test browser has to trust it. This page explains what that means, how to set it up and how to undo it.

## What is installed

Rawbyte creates a **certificate authority** on your computer, unique to your installation. The proxy uses it to make a certificate for each host that you visit. A browser that trusts the authority accepts those certificates.

The private key of the authority stays in the keychain of your system. It is never part of a project, a backup, an export or a remote engine, and no two installations share one.

> [!WARNING]
> A program that trusts this certificate trusts anyone who has its private key. Install it only where you need it, and remove it when your testing ends.

## The easy way: the test browser

::::steps

### Start the proxy

Press [[Mod+K]] and choose **Start proxy**.

### Install the certificate

Choose **Install certificate**. Rawbyte first tells you what it adds, where, and how to remove it. Your system then asks for permission.

### Open the test browser

Choose **Open target browser**. A separate browser profile opens with the proxy already set. Your everyday browser stays as it is.

### Open a page of your target

:::result

The request with its response in **Traffic**.

:::

::::

## What the setup checker tests

The checker goes through the chain in this order and names the first step that fails:

| Step          | Question                                | If it fails                                                                |
| ------------- | --------------------------------------- | -------------------------------------------------------------------------- |
| Listener      | Does the proxy accept connections?      | Another program may use the port. Choose another one in the proxy settings |
| Proxy         | Does the client use the proxy?          | The client ignores the system setting, or has its own                      |
| Trust         | Does the client accept the certificate? | The certificate is missing in the store that this client uses              |
| Reachability  | Can Rawbyte reach the server?           | A firewall, a VPN or an upstream proxy is in the way                       |
| First request | Did a complete request arrive?          | The client may use a protocol that goes around the proxy                   |

## Programs with their own list

Not every program uses the certificate store of the system. Setup covers these separately, where they are present:

- **Firefox** keeps its own list of trusted authorities.
- **Java** programs use the store of their Java installation.

Some programs carry their own list and offer no setting. Others accept only one exact certificate, which is called **pinning**. Rawbyte tells you when a connection fails for that reason. Phones, containers and terminals are covered in [Capture sources](/docs/guides/capture-sources/).

## Hosts that stay encrypted

Rawbyte opens the traffic of hosts in the scope only. A connection to any other host stays encrypted from end to end, and the browser sees the real certificate of that host. [Your own browsing](/docs/concepts/scope-and-gate/#your-own-browsing) explains what is recorded.

Add a host to **pass-through** in the proxy settings if it is in the scope and you still do not want to open its traffic, such as a company login. Rawbyte then forwards it unread and records only the connection.

## Remove the certificate

1. Open **Settings**, then **Proxy**, and find the certificates.
2. Choose to remove the certificate. Your system asks for permission again.
3. Rawbyte looks into each store afterwards and tells you whether the certificate is gone.

Remove it by hand if a device is no longer connected: on a phone, delete the certificate or profile in the security settings. [Uninstall](/docs/start/uninstall/) describes the complete cleanup.

## Next step

[Your first test](/docs/start/first-test/) uses the test browser on a practice app.
