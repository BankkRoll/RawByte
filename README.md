> [!WARNING]
> **Rawbyte is in development and not ready for use.** Many of the features described here are not built yet, and there is no release to download. Expect things to change or break.

<p align="center">
  <img src=".github/app.gif" width="100%" alt="The Rawbyte window: filtering traffic, reading a request and its response, sending it again in Replay, decoding a value, and a conversation with the agent. Sample data.">
</p>

# Rawbyte

A free, open-source desktop workbench for authorized security testing. You and an AI agent work on the same traffic, with the same tools, inside the same scope. Nothing becomes a finding until it is reproduced.

[Download](https://github.com/BankkRoll/RawByte/releases) | [Documentation](https://bankkroll.github.io/RawByte/docs/) | [Website](https://bankkroll.github.io/RawByte/)

## Use it only with permission

Test only systems you own or have clear permission to test. Rawbyte enforces the scope you confirm, but it cannot know whether you are allowed to test it. You are responsible for following the law and the program's rules.

## What makes it different

- **Manual first.** Every feature works without AI.
- **Scope enforced by code.** Every connection passes one gate, including those from packs, scripts and the agent.
- **Proof over guesses.** A finding needs evidence and a passing replay.
- **Your choice of AI.** Local or cloud, or none.
- **Fully open.** No paid tier, account or telemetry.

## Build from source

You need [Rust](https://rustup.rs), [Node.js 22.19 or later](https://nodejs.org), [pnpm](https://pnpm.io/installation) and the [Tauri system packages](https://v2.tauri.app/start/prerequisites/). The setup task checks for each one and tells you what is missing.

```bash
git clone https://github.com/BankkRoll/RawByte.git
cd RawByte
cargo xtask setup
cargo xtask dev
```

| Command | What it does |
| --- | --- |
| `cargo xtask setup` | Check tools and install packages |
| `cargo xtask dev` | Run the desktop app with live reload |
| `cargo xtask test` | Run all tests |
| `cargo xtask lint` | Run every check that CI runs |
| `cargo xtask build` | Build the release app |

## Supported systems

| System | Minimum |
| --- | --- |
| Windows | Windows 10 22H2, x64 or ARM64 |
| macOS | macOS 14, Apple silicon or Intel |
| Linux | Ubuntu 22.04, Debian 12 or a current Fedora, with WebKitGTK 2.50 or later |

## Always free and open

- **Everything is public:** app, engine, packs, prompts, design files and build scripts.
- **No paid tier:** no locked features, license keys, usage caps or trial.
- **No account:** the app works offline. Logins exist only for AI providers you choose.
- **No telemetry:** no analytics or automatic crash upload.
- **No required server:** callback listeners are self-hosted.
- **Open formats:** projects, findings, flows and packs export completely.
- **Verifiable builds:** every release has checksums, a bill of materials and proof of the source code it was built from.

## Responsibility

Rawbyte is free, open-source software. It comes without any warranty, and the maintainers take no responsibility for how it is used or for any damage that results from its use, as far as the law allows. The [license](LICENSE) and the [terms of service](https://bankkroll.github.io/RawByte/terms/) have the details. The [privacy policy](https://bankkroll.github.io/RawByte/privacy/) explains what the app and the website do with data.

## Contributing

Fixes and ideas are welcome, but merging is not guaranteed. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. To report a vulnerability, read [SECURITY.md](SECURITY.md).

## License

The app, engine and official packs are licensed under [AGPL-3.0-or-later](LICENSE). The pack SDK and pack format are licensed under [Apache-2.0](packages/sdk/LICENSE).
