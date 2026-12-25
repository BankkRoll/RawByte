# Contributing

Anyone can open a pull request, but there is no guarantee it will be merged. Rawbyte is built mainly by its maintainers. Every pull request is checked closely, and few from outside are accepted.

## What has the best chance

- A fix for a real bug, with a test that fails without it
- A security, correctness or performance improvement you can demonstrate
- A false positive or missed detection, with a safe example that reproduces it

For anything larger, open an issue before writing code. Cosmetic rewrites, unrequested features and changes you cannot explain or test will be closed.

## Set up

```bash
cargo xtask setup
cargo xtask test
cargo xtask dev
```

`setup` names anything that is missing.

## Before you open a pull request

- Do one thing per pull request, and fill in the template.
- Add tests for success, failure, cancellation and hostile input where they apply.
- Document public items, return typed errors, and never panic in production code.
- Check all outside data at the boundary, with limits.
- Build screens from the shared components and theme tokens, never raw colors.
- Open network connections only through `crates/gate`.
- Run `cargo xtask lint` and `cargo xtask test`.

Write commit subjects as `type(area): summary`, using `feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `build`, `ci` or `chore`. Use the body to explain why.

## Never include

- Real targets, captured customer traffic, tokens or personal data, even in tests
- Code or word lists without a compatible license

Report vulnerabilities through [SECURITY.md](SECURITY.md), not a public issue. Everyone follows the [code of conduct](CODE_OF_CONDUCT.md).
