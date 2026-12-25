---
title: Proxy and intercept
description: Record traffic from browsers, phones and programs, and hold, change, answer or drop messages while they pass.
section: Workbench
order: 2
group: Record
nav: Proxy, intercept
---

The proxy sits between a client and its server and records what they say. Intercept holds a message until you decide what happens to it.

## Start recording

1. Choose **Start proxy**.
2. Choose **Open target browser**. It uses a separate profile, so your everyday browser and its logins stay out of the project.
3. Use the app that you test. Requests appear in [Traffic](/docs/workbench/traffic/).

Rawbyte opens and records the traffic of hosts in the scope. You can still visit any other site: it stays encrypted from end to end, and only the facts of the connection are recorded. [Your own browsing](/docs/concepts/scope-and-gate/#your-own-browsing) has the details.

For HTTPS, Rawbyte needs its certificate in the client. [Set up HTTPS capture](/docs/start/certificate-setup/) takes a minute. For phones, terminals, containers and other programs, see [Capture sources](/docs/guides/capture-sources/).

## Hold a message

1. Open the **Intercept** tab in Traffic.
2. Turn it on with `Ctrl+Shift+I`, or `Cmd+Shift+I` on macOS. Requests, responses and WebSocket messages have separate switches.
3. Do something in the browser. The request waits in the list on the left, with its age.
4. Read or change it in the middle, then decide:

| Action            | Key | Effect                                              |
| ----------------- | --- | --------------------------------------------------- |
| **Forward**       | `F` | Sends the message on, with your changes             |
| **Drop**          | `D` | Throws it away. The client gets no answer           |
| **Edit response** |     | Sends the request, then holds its response          |
| **Answer**        |     | You write the response. The server is not contacted |
| **Forward all**   |     | Empties the list                                    |

A changed message carries a mark, and you can look at the original at any time.

A held request makes the client wait, and many clients give up after some seconds. Rawbyte warns you before that is likely. When you turn intercept off, it asks what should happen to the messages that still wait.

## Hold only what matters

A rule limits what is held, by host, method, path, type, parameter or content. This saves you from forwarding hundreds of images:

| Query                                    | Area  | Holds                          |
| ---------------------------------------- | ----- | ------------------------------ |
| `host:api.example.com method:(POST,PUT)` | Rules | Changes at one API             |
| `path~checkout -type:image`              | Rules | The checkout, without pictures |

If you make the same change again and again, create a [traffic rule](/docs/workbench/rules/) from the message.

## Listeners and modes

The proxy listens on your own computer. Choose **Add listener** for another port or mode:

| Mode        | Use it for                                                                  |
| ----------- | --------------------------------------------------------------------------- |
| Forward     | Clients with a proxy setting. The normal case                               |
| Reverse     | A client that can only be given another server address                      |
| SOCKS       | Programs that speak SOCKS and not HTTP proxy                                |
| Transparent | Programs without any setting. Needs elevated rights, which Rawbyte asks for |

A listener for the network needs a confirmation and access control.

## Protocols

Rawbyte records HTTP/1.1, HTTP/2, WebSocket, server-sent events and gRPC. HTTP/3 works where the client accepts the local certificate. Otherwise Rawbyte falls back to HTTP/2 and shows it. MessagePack, Socket.IO, SignalR and WebTransport are decoded, with the raw bytes next to them.

Very large bodies are written to disk while they pass. If a body was too large to keep completely, it is marked.

## Connection settings

Under **Settings**, then **Proxy**, you can set:

- an upstream HTTP or SOCKS proxy for some hosts, with a sign-in. If it fails, Rawbyte does not connect around it
- client certificates, for servers that ask for one
- your own DNS answers. The scope check sees the same answer
- **pass-through** for hosts in the scope that Rawbyte should not open
- hosts whose certificate errors you accept. They are marked clearly

## When something goes wrong

| What you see                      | What to do                                                                                                                     |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| The port is in use                | Stop the other program, or choose another port                                                                                 |
| An error about trust              | The client does not have the certificate                                                                                       |
| An error about pinning            | The app accepts only its own certificate. See [Capture sources](/docs/guides/capture-sources/#apps-that-pin-their-certificate) |
| An error about the upstream proxy | Check its address and sign-in                                                                                                  |
| Pages hang                        | Intercept may be on. Look at the waiting list                                                                                  |
