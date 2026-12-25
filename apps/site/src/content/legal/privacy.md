---
title: Privacy policy
description: What this website and the Rawbyte app do with data, which connections they make, and where your requests should go.
effective: 2026-12-25
---

**In short:** Rawbyte is software that runs on your computer. The Rawbyte maintainers run no accounts, no analytics and no server that the app reports to. The website is hosted by GitHub, which records visitor IP addresses. The app stores your work on your own disk and sends it only to the places you choose, such as your targets or an AI provider that you connect.

"We" and "the maintainers" mean the Rawbyte maintainers, the people who run the project at https://github.com/BankkRoll/RawByte. This policy covers this website, the desktop app with its engine and command line, and the project's space on GitHub. It covers official builds. A build that somebody else changed may behave differently.

## 1. This website

We collect nothing through this website. It has no analytics, no cookies, no forms, no accounts and no advertising, and its pages load nothing from other hosts.

- **Your choices.** Your browser remembers how you set up the pages, only on your computer. Its local storage keeps the theme (`theme`), the operating system whose steps you want to see (`system`), and whether single-letter keys work (`single-keys`), each only after you choose it. Until you close the tab, its session storage keeps which parts of the documentation menu are open and how far it was scrolled (`sidebar`). None of it is ever sent to us. Clear the site data in your browser to remove it.
- **Search.** Your browser downloads the search index and searches it locally. What you type is not sent anywhere.
- **Links.** If you follow a link to another website, that website's own policy applies.

### Hosting by GitHub

The website runs on GitHub Pages. GitHub [states](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages) that it logs and stores the IP address of each visitor for security purposes, whether or not the visitor is signed in to GitHub. We do not receive that log. The [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) describes how GitHub handles personal data and how to contact it.

## 2. What the app does not do

- It needs no account with us, and there is none to create.
- It sends no telemetry and no usage statistics.
- It does not upload crash reports. A crash report or a diagnostic bundle is a file on your computer. You can read it, delete it or decide to share it.
- It does not send your projects, captured traffic or findings to us.

## 3. What the app stores on your computer

| Data         | Contents                                                                                                                         | Where                                                                                                             |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Projects     | Scope, captured requests and responses, identities, notes, evidence, findings and the activity record                            | The folder `Rawbyte` in your home folder, or one that you choose, with its snapshots and backups                  |
| Secrets      | Passwords, tokens, API keys and the key of the local certificate authority                                                       | The keychain of your system: Windows Credential Manager, the macOS login keychain, or the Secret Service on Linux |
| Settings     | Appearance, shortcuts, proxy, AI and other choices, the name you entered for the AI, and which version of the terms you accepted | The app's folders in your user account                                                                            |
| Logs         | Technical events and errors, with known secrets removed                                                                          | Your user account                                                                                                 |
| Test browser | Profiles with cookies, history and storage of the pages you opened in it                                                         | Your user account                                                                                                 |

When you browse through the proxy, Rawbyte records complete requests only for targets in your scope. For other hosts it records only the facts of the connection: host, address, port, time and size, and for unencrypted requests also the method and status. For a path outside the scope on a host in the scope, it records the same facts with method and status, and neither the path nor the content. You can turn off these entries.

> [!WARNING]
> Captured traffic is stored exactly as it was sent and received. It can contain live passwords and sessions, and personal data of other people. Protect a project folder like a password file.

### Delete everything

1. In Rawbyte, delete your projects for good, and delete the backups and exports that you made elsewhere.
2. Remove the local certificate and the stored identities and API keys.
3. Uninstall the app and delete its folders. On Windows, the uninstaller offers all of this in one list.

[Uninstall completely](/docs/start/uninstall/) has the steps for each system. Uninstalling alone keeps your projects, so that you do not lose work by accident.

## 4. Connections that the app makes

The app connects to other computers only for the purposes in this table. Any computer that you contact learns your IP address, or that of the proxy or remote engine in between.

| Connection                        | When                                                                                                   | What is sent                                                                                                    |
| --------------------------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| Targets                           | When you, or an agent, scan, flow or pack that you allowed, sends a request within the confirmed scope | The request, with the credentials of the identity you chose and the headers your program requires               |
| Your own browsing                 | When you use the test browser or another program through the proxy                                     | Whatever that page or program sends. This traffic may leave the scope. Outside it, we never open the encryption |
| Name lookups                      | Before a connection to a name                                                                          | The host name, to the DNS server of your system or the one you set                                              |
| Update check                      | When you start or allow it. Updates are under **General** in Settings                                  | A request for the current release information. No project data                                                  |
| Packs and tools                   | When you agree to open a pack index or to download a pack or external tool                             | A request for that file. No project data                                                                        |
| Scope import                      | When you import the scope of a program from a platform such as HackerOne                               | The request for that program, with your sign-in for the platform if it needs one                                |
| AI provider                       | Only after you connect one                                                                             | See section 5                                                                                                   |
| Your callback listener            | Only if you set one up                                                                                 | Markers and settings, and a request for new events                                                              |
| Your remote engine                | Only if you pair one                                                                                   | Your commands and the projects that you move there                                                              |
| Outside MCP servers               | Only for a server that you approved by name                                                            | Nothing from the project, unless you allow that server to receive it                                            |
| Cloud provider or blockchain node | Only when you give a pack read-only access for a review, or choose the source of a local fork          | Requests to read the data that you selected                                                                     |

If you set an upstream proxy, it handles your target connections and can see what is not encrypted.

The app draws its window with the web view of your system, for example Microsoft Edge WebView2 on Windows. On Windows, the installer adds WebView2 from Microsoft if it is missing. The maker of your system is responsible for that component and its updates, and its own privacy terms apply.

## 5. AI providers

AI is optional. The app calls no model until you connect one.

- **What is sent.** Your instructions, the name you entered for the AI, and the parts of the project that the task needs. That can include requests, responses, source code, notes and findings.
- **What is replaced.** Secrets that Rawbyte knows are replaced by labels such as `{{admin.token}}`. This cannot find every secret or all personal data. [Secrets and labels](/docs/concepts/secrets-and-labels/) lists the limits.
- **What you can check.** A preview shows the outgoing text after redaction. You can set rules for each host.
- **Who receives it.** The provider that you chose, under your own account or key. If you use your local Claude Code or Codex install, that program sends it, and Rawbyte never sees your login. Its terms and privacy policy decide how long it keeps the data and whether it uses the data for training. We receive nothing.
- **How to avoid it.** Use a model on your own computer and turn on **local only** for the project. This blocks every cloud provider. A model server on another machine counts as remote.

An MCP client that you connect to Rawbyte, such as a coding assistant, can read what you granted it and what you confirm and usually sends that to its own model provider. The policy of that client applies.

[AI and your data](/docs/guides/ai-privacy/) explains these settings.

## 6. Personal data that you capture

A security test can record personal data of the people who use the target. You, or the organization you work for, decide why and how this data is processed. We have no access to it and do not process it for you.

You are therefore responsible for a legal basis, for keeping no more than you need, for protecting the data, and for deleting it when the work ends. Use your own test accounts, stop when you meet real personal data, and check each report before you share it. [Authorized use](/docs/start/authorized-use/) has practical advice.

## 7. The project on GitHub

We use GitHub for source code, issues, pull requests, downloads and private vulnerability reports.

- **Issues, pull requests and commits are public.** So is the name of your account. Anyone can read and copy them, and they can remain in copies and in the Git history after you delete them. Do not post personal data, credentials or customer traffic.
- **Private vulnerability reports** can be read by the maintainers and by people added to the report. We use them to understand and fix the problem and to publish an advisory. We credit you unless you prefer otherwise.
- **Conduct reports** are kept confidential, as the [code of conduct](https://github.com/BankkRoll/RawByte/blob/main/CODE_OF_CONDUCT.md) says.
- **Downloads** come from GitHub, which shows us a total count for each file. It does not show us who downloaded it.

GitHub processes all of this under its own Privacy Statement. We do not copy it into a database of our own, sell it, or use it for advertising.

## 8. Children

The website and the app are made for people who do security testing. They are not directed at children, and we do not knowingly collect data from them. GitHub states that its services are not intended for people under 13.

## 9. Your rights and where to send a request

Depending on where you live, you may have the right to see, correct, delete or receive your personal data, or to object to its use. We hold no user database, so most requests have to go to whoever holds the data:

| Data                                                      | Who can act                                                              |
| --------------------------------------------------------- | ------------------------------------------------------------------------ |
| Projects, settings and secrets in the app                 | You. They are on your computer                                           |
| Visitor logs of this website, and your GitHub account     | GitHub, through the contacts in its Privacy Statement                    |
| Your issues and comments                                  | You can edit or delete them on GitHub. Ask us if you need help           |
| Personal data about you in our repository                 | Us. We can remove content that we control, but not copies made by others |
| Text sent to an AI provider                               | That provider                                                            |
| Data captured during a security test of a service you use | The owner of that service, or the person who tested it                   |

You can also complain to the data protection authority where you live, if there is one.

## 10. Changes to this policy

When the policy changes, we update this page and its date. The link **Earlier versions** at the top shows every change in the public history. We mention an important change in the notes of the next release. A new version does not make an installed app send anything new: that needs an update of the app, which you install yourself.

## 11. Contact

Ask general questions as an [issue on GitHub](https://github.com/BankkRoll/RawByte/issues). Issues are public, so leave personal data out of them.

If the matter is a security problem, or if you need to tell us about exposed personal data, use the [private report form](https://github.com/BankkRoll/RawByte/security/advisories/new). Only the maintainers can read it.
