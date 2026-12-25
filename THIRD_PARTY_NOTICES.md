# Third-party notices

Rawbyte is licensed under [AGPL-3.0-or-later](LICENSE). The pack SDK in `packages/sdk` is licensed under [Apache-2.0](packages/sdk/LICENSE). Parts made by others keep their own licenses.

## Bundled assets

| Asset | Copyright | License |
| --- | --- | --- |
| [Geist Mono](https://github.com/vercel/geist-font) | The Geist Project Authors | [SIL Open Font License 1.1](https://openfontlicense.org/open-font-license-official-text/) |
| [Phosphor Icons](https://github.com/phosphor-icons/react) | Phosphor Icons | [MIT](https://github.com/phosphor-icons/react/blob/master/LICENSE) |
| [shadcn/ui](https://github.com/shadcn-ui/ui) components and stylesheet, changed | shadcn | [MIT](https://github.com/shadcn-ui/ui/blob/main/LICENSE.md) |

## Libraries

The exact Rust and npm packages, with their versions, are in `Cargo.lock` and `pnpm-lock.yaml`. Each build publishes a bill of materials made from both files. To make one yourself, run:

```bash
cargo xtask sbom
```

The files appear in `target/sbom`, in the CycloneDX and SPDX formats. Every release must include them together with the license texts of the libraries it contains.

Only licenses that can be combined with AGPL-3.0-or-later are accepted. `deny.toml` holds the list for Rust and `packages/config/src/licenses.js` the list for npm.

## Not included

Rule sets and word lists with other licenses, such as the Semgrep rules, are never part of Rawbyte. Users download them from their publisher, under the publisher's terms.
