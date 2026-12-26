---
title: Settings
description: Every settings group in Rawbyte with its contents, where a value comes from, and which changes ask you before they apply.
section: Reference
order: 8
---

Press [[Mod+,]] to open the settings, and type a word to find one.

## Settings worth a look

| If you want to                        | Look at                            |
| ------------------------------------- | ---------------------------------- |
| Save disk space                       | **Storage**, retention and cleanup |
| Keep a project away from cloud models | **AI**, local only                 |
| Protect an unattended computer        | **Privacy**, automatic lock        |
| Record no sites outside the scope     | **Privacy**, stored traffic        |
| Leave a banking site encrypted        | **Proxy**, pass-through            |
| Feel at home after another tool       | **Shortcuts**, preset              |

## Groups

| Group       | Contains                                                                          |
| ----------- | --------------------------------------------------------------------------------- |
| General     | Project at startup, language, updates, notifications, backup location             |
| Appearance  | Theme, density, font size, zoom, motion, layout, columns                          |
| Editor      | Line wrap, invisible characters, indentation, formatting, syntax colors           |
| Shortcuts   | Preset, your own keys, conflicts, import and export                               |
| Proxy       | Listeners, protocols, upstream proxy, certificates, pass-through, body limits     |
| Scope       | Rules, rates, number of requests at once, hours, headers, blocked tests           |
| Browser     | Installation, profiles, extensions, proxy and recording                           |
| AI          | Providers, choice of model, local only, budgets, redaction and agent mode         |
| MCP         | Server, clients, permissions, end dates and outside servers                       |
| Permissions | Standard mode, active rules with **Revoke**, connected clients and latest answers |
| Packs       | Sources, permissions, versions, script runtime and external tools                 |
| Callbacks   | Listener, retention, responses and known bots                                     |
| Privacy     | Stored traffic, secret detection, removal on export and automatic lock            |
| Storage     | Location, retention, cleanup, encryption and integrity check                      |
| Remote      | Engines, people, roles and trusted devices                                        |
| Advanced    | Performance, logs, diagnostics and reset by section                               |

## Where a value comes from

Each setting shows its default, its present value and the source of that value. The last source that has a value wins:

1. **Built-in:** the default of Rawbyte
2. **Global:** your choice for all projects
3. **Project:** a choice for this project only
4. **Temporary:** until the app closes

Use a project value when one client needs something special, such as a lower rate or **local only**. Reset a setting to go back to the source before.

## Changes that ask first

Most changes apply at once. These show their effect first, and nothing happens until you choose to apply them:

- changes to certificates, the network, privacy and permissions
- changes that need a restart

An agent or a connected program can ask to change a setting that concerns security. You confirm each change in the app.

## Appearance

| Setting | Values               | Default |
| ------- | -------------------- | ------- |
| Theme   | Dark, Light, System  | Dark    |
| Density | Compact, Comfortable | Compact |

Theme and density are stored in the file `appearance.json` in the app's own configuration folder. [Uninstall](/docs/start/uninstall/) names the folder for each system. Delete the file to return to the defaults.

If the file cannot be written, the app says so and keeps your choice until it closes.

## Set at the first start

The name that an AI uses for you, your AI connection and the first permission mode come from the [welcome screen](/docs/start/app-tour/#the-welcome-screen).
