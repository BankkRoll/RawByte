---
title: Licenses
description: Which license covers which part of Rawbyte, what that means for using and changing it, and how third-party licenses are handled.
section: Project
order: 6
---

You may use Rawbyte for any work, also paid. If you pass on a changed version, or offer one as a service, you also have to share its source code. This page is a summary. The license texts decide.

## Rawbyte itself

| Part                                                     | License                                                         |
| -------------------------------------------------------- | --------------------------------------------------------------- |
| App, engine, libraries, official packs and practice labs | [AGPL-3.0-or-later](https://www.gnu.org/licenses/agpl-3.0.html) |
| Pack SDK and pack format                                 | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0)       |

## What you may do

| You want to                                  | In short                                                   |
| -------------------------------------------- | ---------------------------------------------------------- |
| Use Rawbyte, also for paid work              | Allowed, without conditions on your reports or results     |
| Change it for yourself                       | Allowed                                                    |
| Pass on a changed version                    | Allowed, with the source code under the same license       |
| Offer a changed version as a network service | Allowed, and its users must be able to get the source code |
| Write your own pack with the SDK             | You choose its license                                     |

The licenses cover the code and not the name or logo. The [terms of service](/terms/) explain this, and cover the website and the downloads. They add no condition to the licenses.

## Third-party parts

Only dependencies with licenses that fit together with the AGPL are accepted: 0BSD, Apache-2.0, BSD-2-Clause, BSD-3-Clause, CC0-1.0, ISC, MIT, MIT-0, MPL-2.0, Unicode-3.0 and Zlib. An automatic check refuses others. Each exception has to be named with a reason.

| Included asset                                            | License                   |
| --------------------------------------------------------- | ------------------------- |
| [Geist Mono](https://github.com/vercel/geist-font)        | SIL Open Font License 1.1 |
| [Phosphor Icons](https://github.com/phosphor-icons/react) | MIT                       |

[THIRD_PARTY_NOTICES.md](https://github.com/BankkRoll/RawByte/blob/main/THIRD_PARTY_NOTICES.md) has the current list of assets.

### Rules and word lists

Some collections used in security testing have licenses that do not allow redistribution with Rawbyte. They are not included. You download them from their publisher and accept the terms there.

## List of all packages

Each release includes a bill of materials. It lists each package with its version and license. You can also create it yourself if [syft](https://github.com/anchore/syft) is installed:

```bash
cargo xtask sbom
```

The files are written to `target/sbom` in the formats CycloneDX and SPDX.
