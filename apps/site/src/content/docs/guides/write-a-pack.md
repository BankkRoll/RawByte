---
title: Write a pack
description: Plan, build, test, sign and share your own pack with the SDK, from a simple text template to a compiled module.
section: Guides
order: 10
---

A pack adds your own checks, viewers or tools to Rawbyte. You can use any license for it, because the SDK and the pack format are under Apache-2.0.

::::steps

## Decide what it checks

Begin with one check, and answer these questions before you write code. Rawbyte requires each answer in the pack:

- What weakness does it look for?
- What does it send, and what could that disturb?
- What result is proof, and not only a hint?
- Which harmless behavior looks the same?
- When must it stop?
- How does somebody fix the weakness?

The [web checks](/docs/packs/web/) show good answers.

## Choose a form

Take the simplest form that does the job. A template is easier to review, and people install what they can review.

| Form               | Good for                         | You need                                  |
| ------------------ | -------------------------------- | ----------------------------------------- |
| Template           | One request and a comparison     | Text only                                 |
| Flow               | Several steps with a login       | The [flow editor](/docs/workbench/flows/) |
| Script             | Your own logic                   | JavaScript or Python                      |
| WebAssembly module | Speed, or parsing binary formats | A compiler, such as Rust                  |

## Create the project

The SDK contains a generator, examples and a test runner. The generator asks for the name, the form and the permissions.

:::result

A pack with one working check and its tests.

:::

## Ask for few permissions

A pack starts with nothing: no network, no files, no environment and no secrets. List what it needs:

| Permission          | Means                                                                                     |
| ------------------- | ----------------------------------------------------------------------------------------- |
| Network             | Requests through the [gate](/docs/concepts/scope-and-gate/), inside the scope of the user |
| Files               | Named files, read-only unless output is needed                                            |
| Tools               | Named programs that Rawbyte has checked                                                   |
| More memory or time | Limits that the user sees before a run                                                    |

There is no permission to read a secret. If a request needs a token, use its label, such as `{{identity.token}}`. The engine fills it in.

Each permission makes people think twice before they install the pack. An update that asks for more needs a new approval.

## Test it against both versions

Every check needs two small test servers, and a third case:

| Case                                  | The check must  |
| ------------------------------------- | --------------- |
| A server with the weakness            | Report it       |
| A server where it is fixed            | Stay silent     |
| Something harmless that looks similar | Stay silent too |

The [practice labs](/docs/project/practice-labs/) of Rawbyte are built this way. You can use them as they are, or as a model for your own.

Also test what happens when:

- the user cancels in the middle
- the server is slow, answers with an error or closes the connection
- the answer is huge or broken

## Sign and share

1. Create a publisher key and keep it outside the project, and outside your CI system if you can.
2. Sign the pack with it.
3. Share the file. Others can install it from the file, from an index that you host yourself, or from the public index.

Users see your name, the version, the signature, all permissions, the tools, the licenses and the files before anything is installed.

If your key is stolen, revoke it. Rawbyte then refuses packs that were signed with it.

::::

## Update it

Give each release a new version and say what changed. Rawbyte pins the version that a user installed, and users can go back to an earlier one with their data intact.

## Safe habits

- Prove a weakness with a marker or a computed value. Never use a payload that does harm.
- Do not extract more than you need to show the problem.
- Do not include word lists or code without a license that allows it.
- Treat every answer of a target as hostile input. It can be huge, broken or written to trick your parser.
