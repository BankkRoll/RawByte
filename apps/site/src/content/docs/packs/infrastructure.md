---
title: Infra pack
description: All checks of the infrastructure pack for request boundaries, caches, races, cloud settings, DNS, TLS and exposed services.
section: Packs
order: 4
---

The infra pack looks at what stands around an app: proxies, caches, cloud settings, names, certificates and open services.

> [!WARNING]
> Tests of request boundaries and caches can affect other users of a shared system. Ask the owner first, prefer a test system, and watch the target while they run.

:::facts

- **Permission** Check that the program allows these tests. Many exclude request smuggling and races
- **Cloud and Kubernetes** Create credentials that can only read. The pack needs no more
- **Names** Add the domains to the scope, not only single hosts

:::

## All 19 checks

The risk describes the test, not the severity of the weakness. [Packs](/docs/packs/overview/#risk) explains each level.

:::filter checks

### Request boundaries

The pack compares how the front and back servers read the end of a message, on its own connection.

| ID          | Check                       | What it finds                                     | Proof                                              | Often mistaken for it      | Risk |
| ----------- | --------------------------- | ------------------------------------------------- | -------------------------------------------------- | -------------------------- | ---- |
| `INFRA-C01` | HTTP/1 request boundaries   | Front and back servers disagree on message length | Isolated repeatable desync signal                  | Connection closed normally | High |
| `INFRA-C02` | HTTP/2 downgrade boundaries | Translation changes message structure             | Isolated repeatable signal                         | Protocol error             | High |
| `INFRA-C03` | Browser-reachable desync    | A browser can trigger a boundary problem          | Isolated proof against the tester's own connection | Normal connection reuse    | High |

### Caches

It learns which parts of a request the cache looks at, and tests on addresses that nobody else uses.

| ID          | Check                   | What it finds                                         | Proof                                         | Often mistaken for it    | Risk   |
| ----------- | ----------------------- | ----------------------------------------------------- | --------------------------------------------- | ------------------------ | ------ |
| `INFRA-C04` | Unkeyed cache input     | Response changes from input absent from the cache key | Private test URL shows stored change          | Different cache server   | Medium |
| `INFRA-C05` | Cache deception         | Private page is stored as a public file               | Test account content is available anonymously | Browser cache only       | Medium |
| `INFRA-C06` | Cache key normalization | Cache and app read a URL differently                  | Two test URLs share the wrong entry           | Load-balancer difference | Medium |

### Races

It sends a timed group of requests and checks the final state, not only the answers.

| ID          | Check           | What it finds                             | Proof                       | Often mistaken for it                      | Risk |
| ----------- | --------------- | ----------------------------------------- | --------------------------- | ------------------------------------------ | ---- |
| `INFRA-C07` | Single-use race | One-time action can succeed several times | Verified final test state   | Several success messages, one final change | High |
| `INFRA-C08` | Limit race      | Parallel actions exceed a limit           | Verified total on test data | Display is delayed                         | High |

### DNS, TLS and mail

It reads public records and the handshake.

| ID          | Check             | What it finds                               | Proof                                                      | Often mistaken for it     | Risk    |
| ----------- | ----------------- | ------------------------------------------- | ---------------------------------------------------------- | ------------------------- | ------- |
| `INFRA-C09` | Dangling DNS      | Record points to an unclaimed resource      | Provider response and ownership check; no claim by default | Temporary outage          | Passive |
| `INFRA-C10` | TLS configuration | Weak protocol, certificate or trust setting | Handshake record                                           | Internal test certificate | Passive |
| `INFRA-C11` | Mail protection   | Domain sender policy is absent or weak      | DNS records                                                | Domain does not send mail | Passive |

### Services

It runs or imports port and version scans, and links the results to the map.

| ID          | Check           | What it finds                                          | Proof                           | Often mistaken for it      | Risk |
| ----------- | --------------- | ------------------------------------------------------ | ------------------------------- | -------------------------- | ---- |
| `INFRA-C12` | Exposed service | Unexpected administrative or data service is reachable | Safe version or banner response | Intentional public service | Low  |

### Cloud, Kubernetes and containers

It reads settings of AWS, Azure, Google Cloud and Kubernetes, and looks for public storage.

| ID          | Check                      | What it finds                                  | Proof                                           | Often mistaken for it      | Risk    |
| ----------- | -------------------------- | ---------------------------------------------- | ----------------------------------------------- | -------------------------- | ------- |
| `INFRA-C13` | Cloud public storage       | Unintended anonymous access                    | List or read of approved marker data            | Public assets by design    | Low     |
| `INFRA-C14` | Cloud identity permissions | Identity can gain or use excess access         | Policy path with read-only simulation           | Boundary policy blocks it  | Passive |
| `INFRA-C15` | Cloud network exposure     | Rule exposes a private service                 | Configuration plus permitted reachability check | Later firewall blocks it   | Low     |
| `INFRA-C16` | Metadata protection        | Workload can reach sensitive cloud metadata    | Configuration or authorized callback evidence   | Protected metadata version | Medium  |
| `INFRA-C17` | Kubernetes permissions     | Account or workload has excessive access       | Read-only authorization result                  | Admission rule blocks use  | Passive |
| `INFRA-C18` | Container configuration    | Privileged mode, mounts or secrets create risk | Configuration path                              | Isolated development host  | Passive |
| `INFRA-C19` | Infrastructure code        | Template creates an insecure resource          | Source line and planned resource                | Overridden at deployment   | Passive |

:::

## Read the results

:::facts

- **A closed connection** Is normal. Only a repeatable difference between two servers shows a boundary problem
- **Several success messages** Do not prove a race. Look at the balance, the stock or the coupon afterwards
- **A name that points nowhere** Is a lead. The pack does not claim the resource to prove it, and neither should you without permission

:::
