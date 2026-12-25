---
title: Scope and the gate
description: How Rawbyte keeps tests inside the agreed scope, what it checks before each connection and request, and what it cannot see.
section: Concepts
order: 1
---

The **scope** lists the targets that you confirmed you may test. The **gate** compares every request with that list, and it is the only code that may open a connection to a target.

:::diagram gate

Everything that sends passes the same gate. The code around it cannot open connections, and an automatic check of the source code refuses it if it tries.

:::

This matters most with an agent. A model can be wrong, and a web page can trick it. The gate reads no prompts. It only compares a target with your rules.

## How a rule decides

A rule names a host or an address range, and can add a protocol, ports and a path:

```text scope
example.com
*.example.com
https://api.example.com/v2
192.0.2.0/24:8000-8100
```

:::facts

- **Nothing is allowed by default** A target that no inclusion covers is blocked
- **Exclusions always win** It does not matter which rule is longer, newer or more exact
- **Doubt means no** An inclusion must match the one clear reading of a path. An exclusion matches if any likely reading does, such as an encoded or doubled slash

:::

[Scope rule syntax](/docs/reference/scope-rules/) has every form with tested examples.

## The checks, in order

::::steps

### Before a connection opens

The gate stops at the first check that fails:

1. The stop switch
2. The end date of the scope
3. The testing hours
4. Exclusions, then inclusions
5. Whether the program bans this kind of test
6. Request rate, connections and the total budget

### When the name is looked up

It looks up the name once and checks every address in the answer. One bad address refuses the whole connection.

It then connects to the address that it checked and not to the name, so a second lookup cannot switch the target in between.

### Before each request

It checks the scope again, now with the path. It counts the request and adds the headers that the program requires. A redirect is a new request and gets the same checks.

### While a connection is open

If the scope changes, expires or leaves its testing hours, connections that are no longer allowed are closed.

::::

To see these checks for one address, choose **Test a URL** in [Scope](/docs/workbench/scope/). It names the rule that decided, and sends nothing.

## Special addresses

A target can point its domain name at your own computer, your network or a service that hands out cloud credentials. A tool that follows it would attack you.

So a rule must name such an address on purpose. A domain rule never opens one, and neither does a broad range such as `0.0.0.0/0`.

| Address           | Group          | Why it is special                                   |
| ----------------- | -------------- | --------------------------------------------------- |
| `127.0.0.1`       | Loopback       | Your own machine                                    |
| `10.0.0.1`        | Private        | Your local network                                  |
| `169.254.1.1`     | Link-local     | Devices on the same cable or wireless network       |
| `100.64.0.1`      | Carrier NAT    | Your internet provider's internal network           |
| `169.254.169.254` | Cloud metadata | Gives credentials to programs inside a cloud server |
| `224.0.0.1`       | Multicast      | Many receivers at once                              |
| `192.0.2.1`       | Reserved       | Documentation, tests and future use                 |

To test an app on your own computer, add `127.0.0.1`. For an office network that you may test, add its range, such as `10.20.0.0/16`.

## Limits

Limits protect the target. Each host name starts with these:

| Limit                                               | Default                |
| --------------------------------------------------- | ---------------------- |
| Requests per second                                 | 5                      |
| Requests at once                                    | 4                      |
| Open connections                                    | 16                     |
| Total rate, total at once, total number of requests | None until you set one |

Requests are spaced evenly and not sent in bursts. If the program sets a limit too, the lower one applies.

## Hours, headers and banned tests

:::facts

- **Testing hours** Use the program's own time zone and can run past midnight. Daylight saving changes are handled
- **Required headers** Are added to every request and replace a header of the same name. Headers that control the connection, such as `Host`, cannot be set this way
- **Banned kinds** Block a whole type of work: crawling, scanning, fuzzing, brute force, port scans, load tests, or work by hand

:::

## Stop

Stop closes every connection to a target at once and then saves that state. Anyone may stop, including an agent. An agent may ask to resume, and only a person can allow it.

After a restart, Rawbyte stays stopped. It also starts stopped if it cannot read the saved state.

Stop cannot take back a request that already reached the target, or a name lookup that has started.

## Upstream proxies

You can send traffic through one proxy of your own, with HTTP CONNECT or SOCKS5. It receives the checked address and not the name. If it fails, Rawbyte does not quietly connect without it. Its password stays in the system keychain.

If the proxy must look up names itself, the gate cannot check the address. Only a person can accept these reduced checks.

## Your own browsing

While you test, you also read documentation or sign in elsewhere. What you do yourself in a browser behind the proxy may leave the scope. It has no request limit, and it obeys Stop. Replay, Fuzz, packs and the agent never get this right.

| You open                                         | Rawbyte records                                                      |
| ------------------------------------------------ | -------------------------------------------------------------------- |
| A page in the scope                              | The complete request and response                                    |
| A host outside the scope                         | Only the facts of the connection: host, address, port, time and size |
| A path outside the scope, on a host in the scope | The same facts, with method and status. No path and no content       |

A connection to a host outside the scope stays encrypted from end to end, so Rawbyte cannot read it. Over plain HTTP, it also records the method and status. **Settings**, **Privacy** can turn off these rows.

Rawbyte recognizes your browsing by the listener that receives it, and not by anything the traffic says about itself. A browser that an agent or a flow controls keeps the strict rules.

## Known limits

:::facts

- **Encrypted traffic** The gate cannot look inside HTTPS. It relies on Rawbyte's own HTTP client, which announces every request and refuses to send one that differs. A mistake in that client could hide a request from the gate
- **Paths in headers** Some servers let a header such as `X-Original-URL` replace the path. The client checks the common ones. A server can use one that nobody knows
- **Limits per name** Two names on one server each get the full rate. Set a total limit when hosts share a server
- **Budget after a restart** The count of used requests starts again
- **The clock** If the clock of the computer is set back, an expired scope is valid again
- **Raw TCP** A connection that is not HTTP counts as one request, whatever happens inside
- **Programs that use your listener** A program that sends its traffic through the proxy looks like your browser and has the same freedom. Give the address of the listener only to programs that you trust, and not to an AI tool that runs commands
- **Your permission** The gate knows your rules, and not whether they are right. See [Authorized use](/docs/start/authorized-use/)

:::
