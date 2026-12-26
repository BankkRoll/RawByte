---
title: Web pack
description: All checks of the web pack for injection, scripts in pages, access control, sign-in, sessions and business logic, with their proof.
section: Packs
order: 2
---

The web pack looks for the common weaknesses of web apps. Its checks work on requests that you recorded, so use the app first, with more than one test account.

:::facts

- **Accounts** At least two [identities](/docs/workbench/identities/) from the same tenant, and one from another
- **Callbacks** A [callback listener](/docs/guides/self-host-callbacks/) for the checks that wait for a contact
- **Test data** Several checks change records to prove that this is possible

:::

## All 42 checks

The risk describes the test, not the severity of the weakness. [Packs](/docs/packs/overview/#risk) explains each level.

:::filter checks

### SQL and NoSQL injection

The pack compares pairs of inputs that should make a difference only if they reach the query. It can hand over to sqlmap.

| ID        | Check                  | What it finds                                | Proof                                             | Often mistaken for it             | Risk   |
| --------- | ---------------------- | -------------------------------------------- | ------------------------------------------------- | --------------------------------- | ------ |
| `WEB-C01` | SQL injection, boolean | Input changes a query's true or false result | Repeatable paired difference with controls        | Search or personalization changes | Medium |
| `WEB-C02` | SQL injection, timing  | Input controls query delay                   | Repeated controlled delay beyond baseline         | Slow network or busy server       | Medium |
| `WEB-C03` | SQL injection, error   | Input reaches a database parser              | Linked database error plus a second signal        | Generic validation error          | Medium |
| `WEB-C04` | SQL injection, stored  | Saved input reaches a later query            | Marked input causes a controlled later difference | Background job changes            | High   |
| `WEB-C05` | NoSQL injection        | Input changes query operators or structure   | Controlled result difference on test data         | Type validation response          | Medium |

### Scripts in pages

It follows a harmless marker from the input to the page and tries it in the test browser.

| ID        | Check         | What it finds                               | Proof                                          | Often mistaken for it            | Risk    |
| --------- | ------------- | ------------------------------------------- | ---------------------------------------------- | -------------------------------- | ------- |
| `WEB-C06` | Reflected XSS | Request input runs in the response page     | Harmless marker runs in the test browser       | Text appears but is encoded      | Medium  |
| `WEB-C07` | Stored XSS    | Saved input runs for a later viewer         | Marker runs in a second test identity          | Editor preview only              | High    |
| `WEB-C08` | DOM XSS       | Browser input reaches an executing function | Traced path and marker execution               | Safe sanitizer blocks execution  | Medium  |
| `WEB-C09` | CSP weakness  | Policy does not limit script as intended    | Policy explanation; paired with XSS for impact | Missing policy with no injection | Passive |

### Server-side requests

It uses a callback, and tests how the server reads addresses and redirects.

| ID        | Check                  | What it finds                                     | Proof                                     | Often mistaken for it                   | Risk   |
| --------- | ---------------------- | ------------------------------------------------- | ----------------------------------------- | --------------------------------------- | ------ |
| `WEB-C10` | SSRF                   | Server fetches a chosen address                   | Linked callback from the target server    | Browser or preview bot made the request | Medium |
| `WEB-C11` | Blind SSRF             | Server fetches later without showing output       | Delayed linked callback                   | Mail or security scanner fetch          | Medium |
| `WEB-C12` | SSRF parser difference | Validator and fetcher read an address differently | Allowed test address reaches the listener | DNS caching                             | Medium |

### Access to objects and functions

It uses your identities and the objects that they own.

| ID        | Check            | What it finds                                | Proof                                               | Often mistaken for it              | Risk   |
| --------- | ---------------- | -------------------------------------------- | --------------------------------------------------- | ---------------------------------- | ------ |
| `WEB-C13` | IDOR and BOLA    | One account reaches another account's object | Protected test data or change across owned accounts | Public or shared object            | Medium |
| `WEB-C14` | Function access  | Low role can perform a higher-role action    | Role comparison and verified state                  | Interface hidden but server denies | High   |
| `WEB-C15` | Tenant isolation | One tenant reaches another tenant's data     | Two owned test tenants show the crossing            | Shared reference data              | Medium |
| `WEB-C36` | Mass assignment  | Hidden object fields can be changed          | Protected field changes and is verified             | Field is echoed but ignored        | High   |

### Code and command execution

It looks for a computed value or a callback, always with approval.

| ID        | Check                  | What it finds                             | Proof                                       | Often mistaken for it       | Risk |
| --------- | ---------------------- | ----------------------------------------- | ------------------------------------------- | --------------------------- | ---- |
| `WEB-C16` | Template injection     | Input is evaluated by a server template   | Repeatable harmless computed result         | Client-side template output | High |
| `WEB-C17` | Command injection      | Input reaches an operating-system command | Approved harmless result or linked callback | Unrelated delay             | High |
| `WEB-C18` | Unsafe deserialization | Untrusted object data is decoded unsafely | Safe type or callback signal                | Decode error alone          | High |

### Files, XML and shared objects

| ID        | Check               | What it finds                              | Proof                                       | Often mistaken for it               | Risk   |
| --------- | ------------------- | ------------------------------------------ | ------------------------------------------- | ----------------------------------- | ------ |
| `WEB-C19` | Upload handling     | File type, name or location controls fail  | Harmless file reaches an unsafe behavior    | File is stored but served safely    | High   |
| `WEB-C20` | XML external entity | XML parser resolves outside data           | Linked callback or lab file marker          | Parser accepts but does not resolve | Medium |
| `WEB-C21` | Path traversal      | Input escapes the intended folder          | Approved harmless marker file is read       | Generic file error                  | Medium |
| `WEB-C22` | File inclusion      | Input selects unintended code or template  | Harmless marker behavior                    | Normal page routing                 | High   |
| `WEB-C37` | Prototype pollution | Input changes shared JavaScript properties | Harmless property affects a separate object | Local object merge only             | Medium |

### OAuth, OpenID and SAML

It draws the login flow, then breaks one guarantee at a time with test accounts.

| ID        | Check                    | What it finds                                        | Proof                                          | Often mistaken for it                              | Risk   |
| --------- | ------------------------ | ---------------------------------------------------- | ---------------------------------------------- | -------------------------------------------------- | ------ |
| `WEB-C23` | OAuth redirect and state | Login result can be sent or joined incorrectly       | Two test accounts show the failed binding      | Provider safely rejects the code                   | Medium |
| `WEB-C24` | OAuth PKCE and code use  | Authorization code is not bound or can be reused     | Code works outside its intended session        | Fast duplicate request accepted safely             | Medium |
| `WEB-C25` | OpenID token validation  | Issuer, audience, nonce or signature is not enforced | Server accepts a controlled invalid test token | Client displays it but server rejects              | Medium |
| `WEB-C26` | SAML validation          | Signature, audience, time or subject check fails     | Altered test assertion creates wrong access    | Unsigned outer message with valid signed assertion | High   |

### Sessions, tokens and accounts

It checks what a session can do before login, after logout and without the second factor.

| ID        | Check                  | What it finds                                    | Proof                                                  | Often mistaken for it                     | Risk   |
| --------- | ---------------------- | ------------------------------------------------ | ------------------------------------------------------ | ----------------------------------------- | ------ |
| `WEB-C27` | JWT validation         | Signature, claims or key choice is not enforced  | Protected endpoint accepts an invalid controlled token | Token is only decoded for display         | Medium |
| `WEB-C28` | Session fixation       | Session stays the same across login              | Pre-login session becomes authenticated                | Identifier rotates server-side            | Medium |
| `WEB-C29` | Logout and revocation  | Old session still works                          | Protected request succeeds after expected end          | Cached response                           | Low    |
| `WEB-C30` | Password reset         | Reset link is guessable, reusable or misdirected | Failure shown on owned accounts                        | Link reuse only shows an information page | High   |
| `WEB-C31` | MFA enforcement        | Protected action skips the second factor         | Protected endpoint succeeds before completion          | Page loads but data is denied             | Medium |
| `WEB-C40` | Limits and enumeration | Expected attempt or lookup limits are absent     | Small controlled sample shows missing control          | Silent risk scoring                       | Medium |

### Requests from other sites

| ID        | Check         | What it finds                                  | Proof                                            | Often mistaken for it                | Risk   |
| --------- | ------------- | ---------------------------------------------- | ------------------------------------------------ | ------------------------------------ | ------ |
| `WEB-C32` | CSRF          | Another site can cause an authenticated change | Local proof changes a test account               | SameSite or token blocks it          | High   |
| `WEB-C33` | CORS          | Untrusted origin can read private data         | Test origin reads authenticated content          | Public response or no credentials    | Low    |
| `WEB-C34` | Clickjacking  | Sensitive action works inside a hostile frame  | Local proof performs an action on a test account | Page can be framed but has no action | Medium |
| `WEB-C35` | Open redirect | User input controls an outside destination     | Browser reaches the listener                     | Intentional outside-link page        | Low    |

### Business logic

It repeats, skips and reorders steps with the help of flows.

| ID        | Check                    | What it finds                             | Proof                                         | Often mistaken for it                    | Risk |
| --------- | ------------------------ | ----------------------------------------- | --------------------------------------------- | ---------------------------------------- | ---- |
| `WEB-C38` | Workflow skipping        | Required steps can be skipped or repeated | Invalid final state on test data              | Later review rejects it                  | High |
| `WEB-C39` | Price and quantity logic | Server trusts an unsafe amount            | Test order reaches an invalid recorded amount | Client total changes but server corrects | High |

### Exposure and known problems

| ID        | Check              | What it finds                             | Proof                                    | Often mistaken for it | Risk    |
| --------- | ------------------ | ----------------------------------------- | ---------------------------------------- | --------------------- | ------- |
| `WEB-C41` | Sensitive exposure | Private data or debug output is available | Redacted sample and access level         | Public test value     | Passive |
| `WEB-C42` | Known component    | Version matches a known issue             | Version plus reachable affected behavior | Backported fix        | Passive |

:::

## What it does to the target

Proof is harmless: a marker in place of a script that steals something, a true and false comparison in place of extracted data, and a computed value in place of a command. The pack never reads real data out of a database.

Checks for stored input leave their marker in the target. Remove it after the test, or tell the owner where it is.

## Read the results

Two reports are often wrong:

- **A page that repeats your input** is not a script problem if the input is encoded.
- **A second account that can open an object** proves nothing if the object is public. Compare with a request that must fail.
