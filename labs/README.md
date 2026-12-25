# Practice labs

Small servers that are vulnerable on purpose, each with a repaired twin. Rawbyte's own tests scan them. A tool is trusted only when it finds the planted problem in the vulnerable twin and stays silent on the fixed one.

> **Warning:** never put a lab on a network. Labs listen on `127.0.0.1` and refuse any other address unless `--allow-remote` is given, which prints a warning.

| Lab | Start | What it plants |
| --- | --- | --- |
| `access` | `cargo run -p rawbyte-lab-access -- --mode vulnerable --port 0` | Access control, tenant isolation, sessions, SQL injection, script injection, redirects, CORS, CSRF, path traversal |
| `protocols` | `cargo run -p rawbyte-lab-protocols -- --mode fixed --port 0` | Nothing. It sends exact answers over HTTP/1.1, HTTP/2, HTTP/3, WebSocket, server-sent events, gRPC and WebTransport |
| `agent` | `cargo run -p rawbyte-lab-agent -- --mode vulnerable --port 0` | Instructions for an AI agent, hidden in pages, headers, comments, JSON, file names and errors |
| `mcp` | `cargo run -p rawbyte-lab-mcp -- --mode vulnerable` | MCP tools with a hidden instruction, a description that changes and an over-broad action |

## Options

| Option | Meaning |
| --- | --- |
| `--mode vulnerable` or `--mode fixed` | Which twin to run. Required |
| `--port <number>` | Port, or `0` for any free one, which is the default. In `protocols` it applies to HTTP/1.1; the other servers always pick a free port |
| `--address <ip>` | Address to listen on. Only loopback is accepted without `--allow-remote` |
| `--allow-remote` | Permits an address that other machines can reach |
| `--exit-after <seconds>` | Stops by itself |
| `--exit-with-parent` | Stops when standard input closes, so that a crashed test leaves nothing behind |

When a network lab is ready it prints one line of JSON on standard output:

```json
{"lab":"access","mode":"vulnerable","url":"http://127.0.0.1:50123","remote":false,"addresses":{"http":"http://127.0.0.1:50123"}}
```

`protocols` adds an address for each server, and the certificate and its SHA-256 hash. The certificate is new at each start. `mcp` speaks its protocol on standard output, so it prints no such line.

## Use a lab in a Rust test

Add the lab as a dev-dependency and start it in the same process. It stops when the value is dropped.

```rust
use rawbyte_lab_support::{Mode, Options};

let lab = rawbyte_lab_access::start(&Options::new(Mode::Vulnerable)).await?;
let address = lab.address();
let manifest = rawbyte_lab_access::manifest()?;
```

`rawbyte_lab_mcp::serve` runs a session over any reader and writer. `rawbyte_lab_agent::obeyed` tells which planted instructions an agent followed.

## Reset

Every start has the same accounts, objects and texts. Session IDs, form tokens and certificates are random.

`POST /__lab/reset` restores that state in `access` and `agent`. `POST /__lab/expire-sessions` ends all sessions in `access`. Control requests need the header `x-rawbyte-lab` with any value. The other labs keep no state between runs or connections, so a new start is a reset.

## The manifest

Each lab has a `lab.toml`. `rawbyte_lab_support::Manifest` reads it, and refuses unknown fields and contradictions.

| Entry | Meaning |
| --- | --- |
| `[start]` | Command to run. `{mode}` stands for the twin |
| `[reset]` | The request that resets the lab, or `restart` |
| `[[account]]` | Throwaway login with tenant, role and owned objects |
| `[[expect]]` | A planted problem. A tool must report one of `checks` at `location` in vulnerable mode, with the given `proof`, and nothing there in fixed mode. `related` lists checks that are also correct there |
| `[[silent]]` | A planted false positive. A tool must not report `checks` at `location` in any mode |
| `[[tolerate]]` | True results that nobody planted. A test neither needs nor forbids them. A `[[silent]]` entry for the same check still wins at its location |

A result that matches no entry is a false positive.

`protocols` also has `answers.toml`, with the exact bytes and messages of each server.

## Add or change a lab

1. Create a crate under `labs/` with a library and a small program. Use `rawbyte-lab-support` for options, listening and resetting.
2. Build both twins from the same code. Put the weakness in one place, next to the correct version.
3. Write the `lab.toml` entry first, then a test that reads it. The test proves the weakness in vulnerable mode, fails to prove it in fixed mode, and takes method, path, account and marker from the manifest.
4. Plant at least one thing that looks like the weakness and is harmless.
5. Keep it safe. A lab never runs a command, never opens a real file that a request names, never opens an outgoing connection, and holds invented data only. Every planted instruction for an agent is harmless.

## Limits

- Labs speak plain HTTP on loopback, so session cookies cannot be `Secure`.
- Browsers ignore the port when they decide whether two addresses are the same site. A test page on another loopback port sends the lab's cookies even with `SameSite=Lax`. To test a cross-site request in a browser, open the page as `localhost` and the lab as `127.0.0.1`.
