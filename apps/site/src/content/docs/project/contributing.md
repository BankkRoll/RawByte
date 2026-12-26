---
title: Contributing
description: What kind of contribution has a chance, how to prepare a change to Rawbyte, and how to report a bug usefully.
section: Project
order: 2
---

Anyone can open a pull request, and there is no guarantee that it is merged. Rawbyte is built mainly by its maintainers. Every pull request is checked closely, and few from outside are accepted.

The binding version of this page is [CONTRIBUTING.md](https://github.com/BankkRoll/RawByte/blob/main/CONTRIBUTING.md) in the repository. For questions, see the [FAQ](/docs/project/faq/) first.

## Report a bug

Choose the matching form under [Issues](https://github.com/BankkRoll/RawByte/issues/new/choose). A good report has the version, your system, the exact steps, what you expected and what happened.

> [!WARNING]
> Never include real targets, customer traffic, tokens or personal data. Rebuild the problem with a [practice lab](/docs/project/practice-labs/) or an invented example.

A weakness in Rawbyte itself belongs in a [private report](/docs/project/security/).

## What has the best chance

- a fix for a real bug, with a test that fails without it
- an improvement to security, correctness or speed that you can demonstrate
- a false positive or a missed detection, with a safe example that shows it

Open an issue before you write anything larger. Cosmetic rewrites, features that nobody asked for, and changes that you cannot explain or test will be closed.

## Prepare a change

::::steps

### Build Rawbyte

Follow [Build from source](/docs/project/build-from-source/).

### Make one change

Keep it to one change per pull request.

### Add tests

Cover success, failure, cancellation and hostile input where they apply.

### Run the checks

```bash
cargo xtask lint
cargo xtask test
```

### Write the commit message

Write the subject as `type(area): summary`, such as `fix(query): keep quotes in lists`. The body explains why.

The types are `feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `build`, `ci` and `chore`.

::::

## Rules that are checked automatically

:::facts

- **Network** Only the gate may open network connections
- **Unsafe Rust** Is forbidden in Rawbyte's own code
- **Errors** Production code must return them and never crash on purpose
- **Dependencies** New ones need an accepted [license](/docs/project/licenses/) and must be at least seven days old
- **Interface** Uses shared components and theme colors, no fixed color values

:::
