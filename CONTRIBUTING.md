# Contributing

Thank you for helping. Read the [code of conduct](CODE_OF_CONDUCT.md) first.

## Set up

```bash
cargo xtask setup
cargo xtask test
cargo xtask dev
```

`setup` names anything that is missing. Nothing is installed on your system without asking.

## Choose work

1. Pick an open issue. Those labeled `good first issue` suit a first contribution.
2. Check that no open pull request already covers it.
3. For anything large, open an issue first so the approach can be agreed.

## Make the change

- Branch from `main` with a short name, such as `gate-dns-pinning`.
- Keep one purpose per module, and let names and types explain the code. Comment only on why something is unusual.
- Document every public item. Return typed errors, and never panic in production code.
- Check all outside data at the boundary, with limits.
- Build screens from the shared components and theme tokens, never raw colors.
- Add tests for success, failure, cancellation and hostile input where they apply.
- Run `cargo xtask lint` and `cargo xtask test`.

## Commit

```text
type(area): summary in the imperative

Why the change is needed, wrapped at 80 columns.

Signed-off-by: Your Name <you@example.com>
```

Types are `feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `build`, `ci` and `chore`.

Sign off each commit with `git commit -s`. This certifies the [Developer Certificate of Origin](https://developercertificate.org/): you wrote the change or have the right to submit it. You keep your copyright.

To check messages before pushing, turn on the optional hooks:

```bash
git config core.hooksPath .githooks
```

## Open a pull request

Do one thing per pull request and fill in the template. Security-sensitive paths need two reviews, as listed in [GOVERNANCE.md](GOVERNANCE.md#reviews).

## Never include

- Real targets, captured customer traffic, tokens or personal data, even in tests
- Code or word lists without a compatible license
- Direct network connections outside `crates/gate`

Report vulnerabilities through [SECURITY.md](SECURITY.md), not a public issue.
