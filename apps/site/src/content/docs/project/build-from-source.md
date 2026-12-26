---
title: Build from source
description: Prerequisites and commands to build and run Rawbyte on Windows, macOS and Linux, with fixes for common failures.
section: Project
order: 1
---

You can build Rawbyte on any [supported system](/docs/reference/supported-systems/), to read the code, change it or check what a release contains. To use Rawbyte, the [official release](https://github.com/BankkRoll/RawByte/releases) is easier, and you can update it from the app.

::::::steps

## Install the tools

| Tool                                 | Version             | Notes                                                             |
| ------------------------------------ | ------------------- | ----------------------------------------------------------------- |
| [Git](https://git-scm.com/)          | Any current version | The tasks need a Git checkout, not a downloaded archive           |
| [Rust](https://rustup.rs/)           | 1.100 or later      | With rustup, the version in the repository is installed for you   |
| [Node.js](https://nodejs.org/)       | 22.19 or later      |                                                                   |
| [pnpm](https://pnpm.io/installation) | 10.34 or later      | `corepack enable pnpm` also works where Node.js includes Corepack |
| C compiler                           | Any current version | Compiles SQLite and the compression libraries                     |

## Add the system packages

::::tabs

:::tab Windows

Install the Microsoft C++ Build Tools with the "Desktop development with C++" workload. The window uses WebView2, which is part of current Windows versions.

:::

:::tab macOS

```bash
xcode-select --install
```

:::

:::tab Linux

Rawbyte needs WebKitGTK 4.1, version 2.50 or later. On Ubuntu and Debian:

```bash
sudo apt update
sudo apt install build-essential curl file libayatana-appindicator3-dev librsvg2-dev libssl-dev libwebkit2gtk-4.1-dev libxdo-dev pkg-config wget
```

For Fedora and others, use the package list in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). Tauri is the framework that puts the interface in a desktop window.

:::

::::

## Get the code

```bash
git clone https://github.com/BankkRoll/RawByte.git
cd RawByte
cargo xtask setup
```

`setup` checks each tool, names what is missing, then downloads the Rust and Node.js packages. To work on a certain version, switch to its tag before you build.

## Run it

```bash
cargo xtask dev
```

:::result

The open app. The first start compiles everything, so it takes much longer than later ones. The app reloads when you change the code.

:::

::::::

The [tour of the app](/docs/start/app-tour/) shows you around the window.

## Other tasks

| Command             | What it does                                              |
| ------------------- | --------------------------------------------------------- |
| `cargo xtask test`  | Runs the Rust tests, then the interface tests             |
| `cargo xtask lint`  | Checks formatting, code rules, types and repository rules |
| `cargo xtask build` | Builds the app and its installers for your system         |
| `cargo xtask help`  | Lists every task                                          |

Installers that you build yourself have no [build provenance](/docs/start/verify-a-download/), so nobody else can check where they come from. Use them on your own machine.

The full checks also use cargo-deny, gitleaks, actionlint, zizmor and syft. They are optional. `setup` tells you which of them it did not find.

## Run only the libraries

You can test one library without the interface:

```bash
cargo test -p rawbyte-gate
cargo doc -p rawbyte-query --no-deps --open
```

## When something fails

| What you see                                          | Cause                                                                                 | Fix                                                                                       |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| `setup cannot continue:` with a list                  | A tool is missing or too old                                                          | Install the named tool, open a new terminal and run setup again                           |
| A tool is installed but not found                     | The terminal started before the installation                                          | Open a new terminal                                                                       |
| `link.exe` not found on Windows                       | The C++ workload is missing                                                           | Add it in the Visual Studio Installer                                                     |
| `webkit2gtk-4.1` not found, or too old                | The Linux package is missing or older than 2.50                                       | Install the package above, then update the system. Ubuntu 22.04 needs its current updates |
| Port 5173 is in use                                   | Another development server uses the port                                              | Stop that server. The port is fixed, so the app never opens a page it does not know       |
| `cargo build` complains about a missing `dist` folder | The desktop app embeds the built interface                                            | Use `cargo xtask build` or `cargo xtask test`, which build the interface first            |
| A new package version is refused                      | Versions younger than seven days are blocked, as protection against hijacked releases | Wait, or choose an older version                                                          |
| The build runs out of memory                          | Too many compilers at once                                                            | Limit them, for example with `cargo build -p rawbyte-store -j 2`                          |

If none of these help, [open an issue](https://github.com/BankkRoll/RawByte/issues) with your system, the command and its complete output.
