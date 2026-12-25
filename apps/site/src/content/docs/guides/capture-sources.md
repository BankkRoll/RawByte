---
title: Capture phones, terminals and other programs
description: Record traffic from a browser, terminal, desktop app, container, Android or iOS device, and undo every change afterwards.
section: Guides
order: 1
nav: Capture sources
---

The test browser is the easiest source of traffic, but not the only one. This guide shows how to record other programs and devices. Each source starts from one button, and Rawbyte reverses its changes when you stop it.

## Choose a source

| Source                              | How Rawbyte connects it                                     | Watch out for                                      |
| ----------------------------------- | ----------------------------------------------------------- | -------------------------------------------------- |
| Test browser                        | Starts Chromium, Edge or Firefox with a separate profile    | Nothing. Start here                                |
| A browser that is already open      | An optional extension that you pair with the app            | Its logins and private pages can be recorded       |
| Terminal                            | Opens a new terminal with proxy and certificate variables   | Only programs that respect these variables         |
| Desktop app                         | Starts the app with its own proxy settings                  | Some apps ignore them. Rawbyte tells you           |
| Electron app                        | Starts it with settings, without changing the installed app | Apps with pinning                                  |
| Docker container or Compose project | Adds temporary settings, without editing your Compose file  | Images with their own certificate list             |
| Android emulator                    | Finds running emulators                                     | Images whose system files are locked               |
| Android device                      | Uses the USB cable                                          | Apps decide whether to trust your certificate      |
| iOS simulator                       | Sets it up for you                                          | Works on macOS only                                |
| iOS device                          | Guides you through each step                                | You install and trust the profile by hand          |
| Everything else                     | Transparent capture on the network level                    | Needs elevated rights, which Rawbyte asks for once |

In every case the [setup checker](/docs/start/certificate-setup/) names the first step that does not work.

## A terminal

1. Start the terminal source and choose your shell: PowerShell, cmd, bash, zsh or fish.
2. Run your program in the terminal that opens, for example:

```bash
curl https://api.example.com/health
```

3. The request appears in **Traffic**, with `curl` as the process.

Other terminals are not affected. Close the window, and the settings are gone.

## A container

Choose the container or the Compose project. Rawbyte starts it with an extra, temporary configuration that contains the proxy and the certificate. When you stop the source, start the project as usual, and it is unchanged.

If the program inside refuses the certificate, it probably ships its own list of authorities. Add the certificate to that list in a test image. Never do it in an image that you deploy.

## An Android device

1. Turn on developer options and USB debugging on the device, and connect it.
2. Choose the device in Rawbyte, and allow the connection on its screen.
3. Follow the steps to add the certificate.

Android separates certificates from the user and from the system. Browsers usually accept a user certificate, while most apps accept only system ones, unless their developer allowed it in a debug build. An emulator with a writable system image is often the easier way.

## An iOS device

1. Connect the device to the same network, and scan the code that Rawbyte shows. The code works once and expires.
2. Approve the device in Rawbyte.
3. Install the profile on the device, then turn on full trust for the certificate in the settings.

Delete the profile when you are done.

## A device on the network

The proxy listens only on your own computer. To reach it from another device, add a listener for a network address. Rawbyte warns you first and requires access control, because an open proxy can be used by everybody on that network. Use a network that you control, and remove the listener afterwards.

## What these sources may reach

A program behind the proxy is treated like your own browser. It may leave the scope, has no request limit and obeys **Stop**. Hosts outside the scope stay encrypted, and Rawbyte records only the facts of the connection. See [Your own browsing](/docs/concepts/scope-and-gate/#your-own-browsing).

Do not send an AI tool that runs commands through the proxy. Rawbyte could not tell its requests from yours. [Connect it through MCP](/docs/guides/connect-an-mcp-client/) instead, where the scope and the confirmations apply.

## Apps that pin their certificate

An app with pinning refuses every certificate but its own, so its connection fails while others work. Rawbyte names this cause. You can:

- ask the owner of the app for a build without pinning, which is the best way in a contracted test
- use the Frida adapter of the [client pack](/docs/packs/client/) on a test device. It restores the app afterwards

## Who sent a request?

For local programs, the **Source** column shows the process, and `process:` finds it. If Rawbyte cannot identify the program, it shows that as unknown and does not guess.

| Query                 | Finds                                        |
| --------------------- | -------------------------------------------- |
| `process~curl`        | Traffic of one program                       |
| `has:device since:1h` | Recent traffic from phones and other devices |

## Clean up

Stop the source in Rawbyte before you unplug a device or close the app. Rawbyte then restores proxy settings, routes and temporary files. After a crash, it restores them at the next start.
