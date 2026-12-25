---
title: Scope rule syntax
description: How to write inclusions and exclusions for hosts, addresses, ports and paths, with tested examples of what they allow and block.
section: Reference
order: 5
nav: Scope rules
---

This page gives the exact syntax of scope rules and shows what they match. [Scope and the gate](/docs/concepts/scope-and-gate/) explains the ideas behind them.

Enter rules in [Scope](/docs/workbench/scope/), one in each line. **Test a URL** shows which rule decides.

## Form

```text
[scheme://]host[:port][/path]
```

| Part   | Accepts                                                | If left out                                |
| ------ | ------------------------------------------------------ | ------------------------------------------ |
| Scheme | `http`, `https`, `ws`, `wss`, `tcp`                    | Any protocol                               |
| Host   | A name, `*.` before a name, an IP address or a network | Required                                   |
| Port   | One port, or a range such as `8000-8100`               | Any port. With a scheme, its standard port |
| Path   | The start of a path                                    | Any path                                   |

`ws` counts as `http`, and `wss` as `https`, because a WebSocket starts as a normal request.

## What an inclusion allows

Each row tests one rule alone:

| Rule                       | URL                                | Answer  |
| -------------------------- | ---------------------------------- | ------- |
| `example.com`              | `https://example.com/login`        | Allowed |
| `example.com`              | `http://EXAMPLE.com.:8080/`        | Allowed |
| `example.com`              | `https://api.example.com/`         | Blocked |
| `*.example.com`            | `https://a.b.example.com/`         | Allowed |
| `*.example.com`            | `https://example.com/`             | Blocked |
| `*.example.com`            | `https://notexample.com/`          | Blocked |
| `https://example.com`      | `https://example.com:8443/`        | Blocked |
| `https://example.com`      | `http://example.com/`              | Blocked |
| `https://example.com:8443` | `https://example.com:8443/`        | Allowed |
| `example.com:8000-8100`    | `http://example.com:8080/`         | Allowed |
| `example.com/api`          | `https://example.com/api/users`    | Allowed |
| `example.com/api`          | `https://example.com/apix`         | Blocked |
| `example.com/api`          | `https://example.com/api/../admin` | Blocked |
| `192.0.2.0/24`             | `http://192.0.2.77/`               | Allowed |
| `tcp://192.0.2.10:5432`    | `tcp://192.0.2.10:5432`            | Allowed |

A wildcard covers every level below the name, but not the name itself. To allow both, write two rules.

## What an exclusion blocks

Here `example.com` and `*.example.com` are included, and one exclusion is added:

| Exclusion             | URL                               | Answer  |
| --------------------- | --------------------------------- | ------- |
| `pay.example.com`     | `https://pay.example.com/`        | Blocked |
| `pay.example.com`     | `https://shop.example.com/`       | Allowed |
| `example.com/admin`   | `https://example.com/admin/users` | Blocked |
| `example.com/admin`   | `https://example.com/%61dmin`     | Blocked |
| `example.com/admin`   | `https://example.com/a/../admin`  | Blocked |
| `example.com/admin`   | `https://example.com/public`      | Allowed |
| `https://example.com` | `http://example.com:443/`         | Blocked |

Exclusions are wider than inclusions on purpose:

- They ignore the protocol. An exclusion for `https://` blocks its port for everything.
- They match a path in every likely reading: encoded, doubled, with dots, semicolons or backslashes.
- A path exclusion blocks raw TCP to that host and port completely, because the gate cannot see paths there.

## Rules that are refused

| Refused rule               | Why                                                               |
| -------------------------- | ----------------------------------------------------------------- |
| `*`                        | It would allow the whole internet                                 |
| `*.com`                    | It would allow a whole top-level domain                           |
| `api.*.example.com`        | A wildcard can stand only at the start                            |
| `192.0.2.7/24`             | The address is not the start of the network. Write `192.0.2.0/24` |
| `example.com:0`            | Ports go from 1 to 65535                                          |
| `ftp://example.com`        | Unknown protocol                                                  |
| `https://user@example.com` | Sign-in data does not belong in a rule                            |
| `example.com/a?b=1`        | Rules do not look at the query string                             |

A rule can be up to 2048 bytes long.

## Special addresses

These need a rule that names an address or a network which is completely of that kind:

| Address            | Group          |
| ------------------ | -------------- |
| `127.0.0.1`        | Loopback       |
| `::1`              | Loopback       |
| `10.0.0.1`         | Private        |
| `172.16.0.1`       | Private        |
| `192.168.1.1`      | Private        |
| `fd12::1`          | Private        |
| `169.254.10.10`    | Link-local     |
| `fe80::1`          | Link-local     |
| `100.64.0.1`       | Carrier NAT    |
| `169.254.169.254`  | Cloud metadata |
| `100.100.100.200`  | Cloud metadata |
| `168.63.129.16`    | Cloud metadata |
| `fd00:ec2::254`    | Cloud metadata |
| `224.0.0.1`        | Multicast      |
| `198.51.100.1`     | Reserved       |
| `240.0.0.1`        | Reserved       |
| `::ffff:127.0.0.1` | Loopback       |

The last row shows an IPv4 address inside an IPv6 address. Rawbyte judges the inner one.

This also applies to the result of a name lookup. If `shop.example.com` leads to `192.168.1.1`, the connection is refused, unless a rule names that address or its network.

## Different spellings of one host

Upper case, a dot at the end, percent encoding, international names and unusual forms of an IPv4 address, such as `0x7f.1`, are brought into one form before they are compared. URLs with sign-in data, spaces, backslashes or control characters are refused, because programs disagree on what they mean.
