---
title: Scope and the gate
description: How Rawbyte keeps tests inside the agreed scope, what it checks before each connection and request, and what it cannot see.
section: Concepts
order: 1
---

This page explains how Rawbyte decides whether traffic may leave your machine: the rules you write, the checks behind them, and the cases that they do not cover.

## One way out

The **scope** is the list of targets that you confirmed you may test. The **gate** is the only component that may open a network connection to a target. The proxy, Replay, scans, packs, scripts and the agent all have to ask it. The rest of the code is not allowed to open connections itself, and an automatic check on the source code refuses it.

This matters most with an agent. A model can be wrong, or a web page can trick it. The gate does not read prompts. It compares a target with your rules.

## Inclusions and exclusions

A rule names a host or an address range, and can add a protocol, ports and a path. These are typical inclusions:

```text scope
example.com
*.example.com
https://api.example.com/v2
192.0.2.0/24:8000-8100
```

Three principles decide every case:

- **Nothing is allowed by default.** A target that no inclusion covers is blocked.
- **Exclusions always win.** It does not matter which rule is longer, newer or more exact.
- **When in doubt, block.** An inclusion must match in the one clear reading of a path. An exclusion matches if any likely reading matches, such as an encoded or doubled slash.

[Scope rule syntax](/docs/reference/scope-rules/) has every form with tested examples.

## Special addresses

Some addresses lead to your own machine, your private network or a service that hands out cloud credentials. A target can point its domain name at such an address. If a tool followed it, your test would attack your own network.

So a special address needs a rule that names it on purpose. A domain rule never opens one, and neither does a broad range such as `0.0.0.0/0`.

| Address           | Group          | Why it is special                                   |
| ----------------- | -------------- | --------------------------------------------------- |
| `127.0.0.1`       | Loopback       | Your own machine                                    |
| `10.0.0.1`        | Private        | Your local network                                  |
| `169.254.1.1`     | Link-local     | Devices on the same cable or wireless network       |
| `100.64.0.1`      | Carrier NAT    | Your internet provider's internal network           |
| `169.254.169.254` | Cloud metadata | Gives credentials to programs inside a cloud server |
| `224.0.0.1`       | Multicast      | Many receivers at once                              |
| `192.0.2.1`       | Reserved       | Documentation, tests and future use                 |

To test a lab on your own machine, add `127.0.0.1` as a rule. For an office network that you may test, add its range, such as `10.20.0.0/16`.

## What is checked, and when

Before a connection opens, the gate checks in this order:

1. The stop switch
2. The end date of the scope
3. The testing hours
4. Exclusions, then inclusions
5. Whether the program bans this kind of test
6. Request rate, connections and the total budget

Then it looks up the name once and checks every address in the answer. One bad address refuses the whole connection. It connects to an address that it has just checked, not to the name, so a second lookup cannot switch the target in between.

Before each request on that connection, it checks the scope again, now with the path. It also counts the request and adds the headers that the program requires. A redirect is a new request, so it is checked like any other.

If the scope changes, expires or leaves its testing hours, connections that are no longer allowed are closed.

## Limits

Limits protect the target. These are the starting values for each host name:

| Limit                                               | Default                |
| --------------------------------------------------- | ---------------------- |
| Requests per second                                 | 5                      |
| Requests at once                                    | 4                      |
| Open connections                                    | 16                     |
| Total rate, total at once, total number of requests | None until you set one |

Requests are spaced evenly instead of sent in bursts. If the program sets its own limit, the lower value of each pair applies.

## Testing hours, headers and banned tests

- **Testing hours** use the program's own time zone and can run past midnight. Daylight saving changes are handled.
- **Required headers** are added to every request and replace a header of the same name. Headers that control the connection, such as `Host`, cannot be set this way.
- **Banned kinds** block a whole type of work: crawling, scanning, fuzzing, brute force, port scans or load tests. Work by hand can be banned as well.

## Stop

Stop closes every target connection first and saves the state after that. Anyone may stop, including an agent. An agent may ask to resume, and only a person can allow it. After a restart, Rawbyte stays stopped, and it also starts stopped if the saved state cannot be read.

A request that already reached the target cannot be taken back. A name lookup that has started cannot be recalled either.

## Upstream proxies

You can send traffic through one proxy of your own, with HTTP CONNECT or SOCKS5. The proxy receives the checked address, not the name. Its password stays in the system keychain. If the proxy fails, Rawbyte does not quietly connect without it.

If a proxy must do the name lookup itself, the gate cannot check the address. Only a person can accept these reduced checks.

## Your own browsing

While you test, you will also open documentation or sign in elsewhere. What you do yourself in a browser behind the proxy may therefore leave the scope. It has no request limit, and it still obeys Stop. Replay, Fuzz, packs and the agent never get this right.

What Rawbyte sees and records depends on the target:

| You open                                         | Rawbyte records                                                      |
| ------------------------------------------------ | -------------------------------------------------------------------- |
| A page in the scope                              | The complete request and response                                    |
| A host outside the scope                         | Only the facts of the connection: host, address, port, time and size |
| A path outside the scope, on a host in the scope | The same facts, with method and status. No path and no content       |

The connection to a host outside the scope stays encrypted from end to end. Rawbyte passes it on and cannot read it. Over plain HTTP, the method and status are recorded as well. You can also turn off the recording of these rows under **Settings**, then **Privacy**.

Rawbyte recognizes your browsing by the listener that receives it, and not by anything that the traffic says about itself. A browser that an agent or a flow controls keeps the strict rules.

## Ask why

For any URL, the gate can list each check with its result and name the rule that decided. Choose **Test a URL** in [Scope](/docs/workbench/scope/) to see this list. Nothing is sent.

## Known limits

- **Encrypted traffic.** The gate cannot look inside HTTPS. It relies on Rawbyte's own HTTP client, which announces every request before it sends it and refuses one that differs from what it announced. A mistake in that client could therefore hide a request from the gate.
- **Paths in headers.** Some servers let a header such as `X-Original-URL` replace the path. The client knows the common ones and checks them too. A server can use a header of its own that nobody knows.
- **Limits per name.** Rates count names and not servers, so two names on one server each get the full rate. Set a total limit when hosts share a server.
- **Budget after a restart.** The count of used requests starts again.
- **The clock.** If the computer's clock is set back, an expired scope is valid again.
- **Raw TCP.** A connection that is not HTTP counts as one request, whatever happens inside.
- **Programs that use your listener.** A program on your computer that sends its traffic through the proxy looks like your browser, so it has the same freedom. Give the address of the listener only to programs that you trust, and not to an AI tool that runs commands.
- **Your permission.** The gate knows your rules, not whether they are right. See [Authorized use](/docs/start/authorized-use/).
