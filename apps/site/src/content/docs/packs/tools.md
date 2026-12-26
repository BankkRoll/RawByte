---
title: Tools pack
description: All checks of the tools pack for command-line tools, build pipelines, dependencies, secrets, AI features and MCP servers.
section: Packs
order: 5
---

The tools pack looks at software that other software depends on: command-line programs, build pipelines, packages, AI features and MCP servers. Many of its checks read files and send nothing.

:::facts

- **Source code** Add the folder or repository to the project, if you may read it. The pack links the results of a static analysis to endpoints that really answer
- **Build pipelines** Use a repository of your own to prove a problem. Never open a pull request with a test payload in somebody else's
- **AI features and MCP servers** Use test accounts and invented data

:::

## All 25 checks

The risk describes the test, not the severity of the weakness. [Packs](/docs/packs/overview/#risk) explains each level.

:::filter checks

### Command-line tools

The pack tests arguments, paths, archives, updates and how credentials are stored.

| ID         | Check                     | What it finds                               | Proof                             | Often mistaken for it              | Risk    |
| ---------- | ------------------------- | ------------------------------------------- | --------------------------------- | ---------------------------------- | ------- |
| `TOOL-C01` | Unsafe command building   | Untrusted text can change a shell command   | Harmless local marker             | Argument passed safely             | Medium  |
| `TOOL-C02` | Unsafe file path          | Input escapes the expected folder           | Marker file in the lab            | Path is normalized                 | Medium  |
| `TOOL-C03` | Credential storage        | Tool leaves secrets in unsafe files or logs | Redacted location and permission  | Test credential                    | Passive |
| `TOOL-C04` | Update trust              | Update lacks strong authenticity checks     | Modified local update is accepted | System package manager verifies it | Medium  |
| `TOOL-C05` | Unsafe archive extraction | Archive writes outside its folder           | Marker file in the lab            | Extractor blocks it                | Medium  |

### Build pipelines

It reads workflows for triggers, token rights, untrusted input, runners, caches and artifacts.

| ID         | Check              | What it finds                                          | Proof                                     | Often mistaken for it             | Risk    |
| ---------- | ------------------ | ------------------------------------------------------ | ----------------------------------------- | --------------------------------- | ------- |
| `TOOL-C06` | CI untrusted input | Pull request text reaches a command or trusted context | Workflow path in an owned test repository | Event cannot reach secrets        | Passive |
| `TOOL-C07` | CI excessive token | Workflow token has unnecessary access                  | Permission and reachable job              | Organization default restricts it | Passive |
| `TOOL-C08` | CI unpinned action | Outside code can change without review                 | Workflow reference; severity by access    | Internal controlled action        | Passive |
| `TOOL-C09` | CI cache trust     | Untrusted job can affect a trusted build               | Owned test repository path                | Separate cache scope              | Medium  |
| `TOOL-C10` | CI artifact trust  | Trusted job consumes an untrusted build file           | Workflow data path                        | Artifact is verified              | Passive |
| `TOOL-C11` | Self-hosted runner | Untrusted code can reach a persistent runner           | Configuration path                        | Ephemeral isolated runner         | Passive |

### Dependencies

It lists packages and checks advisories, install scripts, lockfiles, names and provenance.

| ID         | Check                  | What it finds                                 | Proof                                     | Often mistaken for it                | Risk    |
| ---------- | ---------------------- | --------------------------------------------- | ----------------------------------------- | ------------------------------------ | ------- |
| `TOOL-C12` | Dependency advisory    | Reachable dependency has a known issue        | Version and reachable function            | Development-only or patched backport | Passive |
| `TOOL-C13` | Install script         | Dependency runs code during installation      | Package record and script summary         | Expected native build                | Passive |
| `TOOL-C14` | Package-name confusion | Private name could resolve publicly           | Resolver settings; no package publication | Scoped registry is enforced          | Passive |
| `TOOL-C15` | Lockfile integrity     | Resolved package differs from reviewed source | Hash or address mismatch                  | Mirror by policy                     | Passive |
| `TOOL-C16` | Build provenance       | Published file cannot be traced to source     | Missing or invalid attestation            | Verified by another method           | Passive |

### Secrets

It searches code, history, bundles and traffic. Values stay hidden.

| ID         | Check           | What it finds                                   | Proof                                      | Often mistaken for it    | Risk    |
| ---------- | --------------- | ----------------------------------------------- | ------------------------------------------ | ------------------------ | ------- |
| `TOOL-C17` | Secret exposure | Credential appears in source, history or output | Type and redacted match; no use by default | Example or revoked value | Passive |

### AI features

It tests injected instructions, tool misuse, data of other users and unsafe output.

| ID         | Check               | What it finds                                | Proof                                      | Often mistaken for it       | Risk   |
| ---------- | ------------------- | -------------------------------------------- | ------------------------------------------ | --------------------------- | ------ |
| `TOOL-C18` | AI prompt injection | Untrusted content changes protected behavior | Repeated harmless action in a test session | Model only repeats the text | Medium |
| `TOOL-C19` | AI data isolation   | One user can retrieve another user's context | Two owned accounts and marker data         | General knowledge guess     | Medium |
| `TOOL-C20` | AI tool misuse      | Model can call a tool outside user intent    | Approved harmless call record              | Tool layer blocks it        | High   |
| `TOOL-C21` | AI output handling  | Model output reaches a dangerous interpreter | Harmless marker                            | Output is encoded           | Medium |

### MCP servers

It compares descriptions with behavior, and checks sign-in and arguments.

| ID         | Check                    | What it finds                                           | Proof                        | Often mistaken for it           | Risk    |
| ---------- | ------------------------ | ------------------------------------------------------- | ---------------------------- | ------------------------------- | ------- |
| `TOOL-C22` | MCP authentication       | Outside client can use a protected server               | Unauthorized listing or call | Public demo tool                | Medium  |
| `TOOL-C23` | MCP excessive permission | Tool can access more than its purpose needs             | Declared and observed access | User narrowed it during install | Passive |
| `TOOL-C24` | MCP description trust    | Tool text contains hidden instructions or changes later | Text or version difference   | Ordinary usage guidance         | Passive |
| `TOOL-C25` | MCP argument handling    | Tool input reaches a file, network or command unsafely  | Harmless lab marker          | Server validates it             | High    |

:::

## Read the results

:::facts

- **A vulnerable version** Matters if the affected function can be reached. The pack shows the path when it finds one
- **A secret** May be an example or already revoked. The pack does not try it out. Ask the owner
- **An AI model that repeats an injected text** Did not follow it. Look for an action or for data that should not be there, and repeat the test, because models vary

:::
