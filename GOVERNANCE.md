# Governance

## Commitments

These rules define the project:

- **Everything is public.** App, engine, packs, prompts, design files, build scripts and roadmap live in the open.
- **No paid tier.** No locked features, license keys, usage caps, trial or "pro" build.
- **No account.** The app opens and works offline. Logins exist only for AI providers the user chooses.
- **No telemetry.** No analytics or automatic crash upload. A crash report is a local file the user can read and share.
- **No required server.** The project hosts nothing the app depends on. Callback listeners are self-hosted.
- **Open formats.** Projects, findings, flows and packs use documented formats and export completely.
- **Verifiable builds.** Signed releases, a published bill of materials and build provenance.

Changing a commitment needs a public proposal, at least 30 days of discussion, and agreement from every active maintainer. A change never applies to releases that already exist.

## Roles

| Role | Can do | How to get it |
| --- | --- | --- |
| Contributor | Open issues and pull requests | Take part |
| Reviewer | Approve changes in one area | A record of good reviews, and an invitation from a maintainer |
| Maintainer | Merge, release and moderate | Agreement of the active maintainers |

The current maintainer is [@BankkRoll](https://github.com/BankkRoll).

A maintainer who has been inactive for six months moves to emeritus status and loses release and merge access. They can ask to return.

## Decisions

- Most changes are decided in their pull request.
- Lasting choices are discussed in an issue labeled `needs decision`, and the outcome is written there.
- When people disagree, the maintainers look for agreement first, then vote. A simple majority decides, except for the commitments above.

## Reviews

- Every change needs one approval from someone other than its author.
- Changes to the gate, sandbox, command layer, update signing or CI workflows need two.
- While the project has a single maintainer, these rules cannot be met from inside the project. Such merges are labeled `needs-second-review` and must be reviewed before version 1.0.

## Releases

Only maintainers can release. A release is built by CI from a protected tag, needs approval in the release job, and must have no open critical or high security issue.
