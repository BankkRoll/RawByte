---
title: Client pack
description: All checks of the client pack for browser features, extensions, desktop apps, Android and iOS apps, and privacy.
section: Packs
order: 6
---

The client pack tests what runs on the user's side: pages in the browser, extensions, desktop apps, mobile apps, and what they send to others.

:::facts

- **Pages and extensions** Use the [test browser](/docs/workbench/browser/)
- **Desktop apps** Install the app on a test computer or in a virtual machine
- **Mobile apps** Use an emulator or a device without private data. [Capture sources](/docs/guides/capture-sources/) explains how to connect it
- **App package** Have it at hand. The pack unpacks it inside the sandbox

:::

## All 19 checks

The risk describes the test, not the severity of the weakness. [Packs](/docs/packs/overview/#risk) explains each level.

:::filter checks

### Browser

The pack checks messages between windows, storage, service workers and extensions.

| ID         | Check                 | What it finds                                         | Proof                               | Often mistaken for it  | Risk    |
| ---------- | --------------------- | ----------------------------------------------------- | ----------------------------------- | ---------------------- | ------- |
| `CLNT-C01` | Message origin        | Page accepts sensitive messages from any origin       | Local page causes a test action     | Message has no effect  | Medium  |
| `CLNT-C02` | Message target        | Page sends private data to any receiver               | Test page receives marker data      | Public status message  | Low     |
| `CLNT-C03` | Browser storage       | Long-lived sensitive value is exposed to page scripts | Redacted value type and lifetime    | Public identifier      | Passive |
| `CLNT-C04` | Service worker        | Worker handles untrusted routes or content unsafely   | Test profile shows changed behavior | Scope prevents it      | Medium  |
| `CLNT-C05` | Extension permissions | Extension can access more than needed                 | Manifest and unused permission      | Optional permission    | Passive |
| `CLNT-C06` | Extension message     | Website can call a privileged extension action        | Test page performs harmless action  | Origin check blocks it | Medium  |

### Desktop

It reads the settings of Electron and Tauri apps, and tests links, local services and updates.

| ID         | Check              | What it finds                                 | Proof                                  | Often mistaken for it                  | Risk    |
| ---------- | ------------------ | --------------------------------------------- | -------------------------------------- | -------------------------------------- | ------- |
| `CLNT-C07` | Electron isolation | Page can reach desktop privileges             | Configuration and harmless lab marker  | Window only loads local content        | Medium  |
| `CLNT-C08` | Tauri permission   | Window has unnecessary commands or paths      | Capability file and reachable command  | Command checks access again            | Passive |
| `CLNT-C09` | Deep link          | Outside link causes an unsafe app action      | Harmless test action                   | Confirmation is required               | Medium  |
| `CLNT-C10` | Local service      | Website or local user can call an app service | Local proof with test data             | Token and origin are checked           | Medium  |
| `CLNT-C11` | Desktop update     | Update channel or signature check is weak     | Rejected or accepted local test update | Operating-system store handles updates | Medium  |

### Mobile

It lists entry points of Android and iOS apps, and checks storage, links and transport.

| ID         | Check                      | What it finds                                           | Proof                             | Often mistaken for it        | Risk    |
| ---------- | -------------------------- | ------------------------------------------------------- | --------------------------------- | ---------------------------- | ------- |
| `CLNT-C12` | Android exported component | Another app can call a private component                | Test app performs harmless call   | Permission protects it       | Medium  |
| `CLNT-C13` | Android links              | Untrusted link opens a privileged screen                | Test link and app state           | User confirmation            | Low     |
| `CLNT-C14` | Mobile storage             | Sensitive data is stored without suitable protection    | Redacted file type on test device | Encrypted system storage     | Passive |
| `CLNT-C15` | Mobile transport           | App accepts an untrusted certificate                    | Controlled proxy test             | Debug build only             | Medium  |
| `CLNT-C16` | iOS links and schemes      | Another app can intercept or trigger a sensitive action | Test app and link                 | Verified link is required    | Medium  |
| `CLNT-C17` | iOS app protection         | Sensitive file or keychain rule is too broad            | Configuration and redacted entry  | Accessible only after unlock | Passive |

### Privacy

It maps which personal data goes to which third party, before and after consent.

| ID         | Check               | What it finds                              | Proof                                     | Often mistaken for it      | Risk    |
| ---------- | ------------------- | ------------------------------------------ | ----------------------------------------- | -------------------------- | ------- |
| `CLNT-C18` | Third-party sharing | Personal data goes to an unexpected party  | Traffic field, receiver and consent state | Hash of test value         | Passive |
| `CLNT-C19` | Consent failure     | Tracking begins before or despite a choice | Repeated clean-session comparison         | Strictly necessary service | Passive |

:::

## Apps that refuse the proxy

An app that pins its certificate does not talk to Rawbyte. Ask for a build without pinning if you can. On a test device, the pack can use Frida to get past this, and it restores the app afterwards.

## Read the results

:::facts

- **A public identifier in the storage** Is not a secret. Look at what somebody could do with the value
- **An exported component** Matters only if another app can cause something with it
- **A request before consent** Can be strictly necessary for the service. Compare several clean sessions, and leave the legal judgment to somebody who can make it

:::
