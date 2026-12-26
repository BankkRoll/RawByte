---
title: Troubleshooting
description: Find a problem by what you see on the screen, with the likely cause and the fix, and learn how to report a problem safely.
section: Guides
order: 11
---

Type a word of the message or the symptom into the filter. Each row names the usual cause and the fix.

:::filter problems

## Nothing appears in Traffic

| What you see                              | Cause                                                  | Fix                                                                                     |
| ----------------------------------------- | ------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| The page loads, but no request appears    | The browser does not use the proxy                     | Use **Open target browser**, or run the [setup checker](/docs/start/certificate-setup/) |
| The table is empty and shows **No match** | A filter hides the rows                                | Choose **Clear filters**                                                                |
| New rows do not arrive                    | The live view is paused                                | Turn off **Pause live updates**, or go to the latest row                                |
| Traffic of one app is missing             | The app ignores the proxy or uses its own network path | See [Capture sources](/docs/guides/capture-sources/)                                    |
| Pages load over HTTP/3 without a trace    | The client goes around the proxy                       | Turn off HTTP/3 in that client. It then uses HTTP/2                                     |

## The browser shows a certificate warning

| What you see                   | Cause                                             | Fix                                                                                |
| ------------------------------ | ------------------------------------------------- | ---------------------------------------------------------------------------------- |
| A warning on every HTTPS page  | The certificate is not installed for this browser | Choose **Install certificate**. Firefox needs its own step                         |
| A warning in one app only      | The app has its own list of authorities           | Add the certificate there, if it has a setting                                     |
| One app fails, all others work | The app pins its certificate                      | See [apps that pin](/docs/guides/capture-sources/#apps-that-pin-their-certificate) |
| It worked before               | The certificate was replaced or removed           | Install it again, and remove the old one                                           |

## Nothing is sent

| What you see                                       | Cause                                                           | Fix                                                                               |
| -------------------------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| **Blocked by scope**                               | No rule allows the target, or an exclusion covers it            | Choose **Edit scope** and read the named rule. Use **Test a URL** to try a change |
| The address is loopback, private or cloud metadata | Special addresses need a rule of their own                      | Add the address or its network, if you may test it                                |
| Target traffic is stopped                          | **Stop** was pressed, or Rawbyte could not read the saved state | Check why it was stopped, then resume and confirm it                              |
| The scope has expired                              | The end date has passed                                         | Renew it only if your permission was renewed too                                  |
| Outside the testing hours                          | The program allows tests only at certain times                  | Wait, or correct the hours and their time zone                                    |
| **Approval needed**                                | An action waits for you                                         | Open **Approvals** in the top bar                                                 |
| **Rate limited**                                   | A limit of the scope, or the target asks you to slow down       | Wait. Raise the limit only if the program allows it                               |

## A row has no content

| What you see                               | Cause                                                            | Fix                                           |
| ------------------------------------------ | ---------------------------------------------------------------- | --------------------------------------------- |
| Only host, port, time and size             | You opened a host outside the scope. Its traffic stays encrypted | Add the host to the scope, if you may test it |
| A request without a path                   | The path is outside the scope, on a host in the scope            | Check the rule with **Test a URL**            |
| No row at all for a site outside the scope | Recording of these rows is off                                   | Turn it on under **Settings**, **Privacy**    |

## The answer is not what you expect

| What you see                                               | Cause                                                         | Fix                                                                   |
| ---------------------------------------------------------- | ------------------------------------------------------------- | --------------------------------------------------------------------- |
| Every request is refused with `401`, or leads to the login | The session expired                                           | Choose **Refresh session** in Identities, and check the login test    |
| The request differs from what you typed                    | Automatic fixes are on, or a traffic rule changed it          | Look at the fixes in Replay, and search for `has:rule`                |
| `variable` with a name `is missing`                        | A variable has no value                                       | Define it, or add a default such as `{{name ?? "guest"}}`             |
| Broken text in the body                                    | The declared character set is wrong                           | Look at the raw view. Rawbyte shows the declared and the detected set |
| The body ends early                                        | It was too large to store completely, or the connection broke | The inspector says which. Raise the body limit if you need all of it  |

## The app or a project does not open

| What you see                             | Cause                                  | Fix                                                                                                      |
| ---------------------------------------- | -------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Windows or macOS refuses to open the app | The system does not know the publisher | See [Install on Windows](/docs/start/install-windows/) or [Install on macOS](/docs/start/install-macos/) |
| The project is already open              | Another window or engine uses it       | Close it there first                                                                                     |
| The project has a newer format           | It was opened with a newer Rawbyte     | [Update](/docs/start/updates/) this computer                                                             |
| The keychain is locked or missing        | The system keychain is not available   | Unlock it. On Linux, start GNOME Keyring or KWallet                                                      |
| **Low storage**                          | The disk is almost full                | Choose what to delete, or move the project                                                               |
| Rawbyte closed during a test             | A crash                                | Open it again. It restores the project and says what it recovered                                        |

:::

> [!WARNING]
> Never click through a certificate warning in your everyday browser to make a test work.

## Everything is slow

- **Search less.** Narrow a search with `host:` or `since:` before you search in bodies.
- **Help a regular expression.** On bodies it has to read each candidate. Add another condition.
- **Reduce the table.** Group similar requests, and clean up traffic that you no longer need.
- **Look for a running scan** under **Jobs** in the bottom bar.

## The agent does not work

- [Connect an AI provider](/docs/guides/connect-ai/#when-something-goes-wrong) covers connections, refusals and budgets.
- [Connect an MCP client](/docs/guides/connect-an-mcp-client/#when-something-goes-wrong) covers outside clients.

## Get help

1. Look into the local log under **Settings**, **Advanced**.
2. Create a diagnostic bundle in the same place. Rawbyte lists each file and field before it creates the bundle, removes known secrets, and never uploads it.
3. [Open an issue](https://github.com/BankkRoll/RawByte/issues/new/choose) with your version, your system, the exact steps and the exact message.

> [!WARNING]
> Issues are public. Never add client names, captured traffic, tokens or personal data. Rebuild the problem with a [practice lab](/docs/project/practice-labs/) or an invented example.

A weakness in Rawbyte itself does not belong there either. [Report it privately](/docs/project/security/).
