---
title: Map
description: See the hosts, endpoints, parameters, roles and technologies of a target, how they connect, and what is untested.
section: Workbench
order: 1
group: Judge
---

The map shows what a target consists of: hosts, endpoints, parameters, roles, objects, technologies and third parties, with the links between them.

## Fill the map

The map grows while you work. It takes its information from:

- recorded traffic
- OpenAPI files and other descriptions of an API
- JavaScript bundles and source maps
- source code and mobile packages
- results of the crawler, packs and the agent
- what you add by hand

Import a description or a package to see endpoints that you have not visited. That is often where the interesting ones are.

## Facts and guesses

Each node names its source and how certain it is. An endpoint that answered is a fact. A path found in a script is a guess until somebody requests it. If two sources disagree, for example about a parameter, the map shows both.

## Three views

| View    | Best for                                             |
| ------- | ---------------------------------------------------- |
| Outline | Looking up an endpoint, and working by keyboard      |
| Table   | Sorting and filtering                                |
| Graph   | Connections, such as which roles reach which objects |

A large graph starts grouped by host and feature. Use **Group by** to change that, and **Fit to view** to see everything.

Select a node to see its evidence, technologies, parameters, identities, tests and findings. From there you can start a test.

## Find what is untested

Each node shows its test state as a color and a word: untested, tested, blocked or finding. Queries work here too:

| Query                              | Area | Finds                                  |
| ---------------------------------- | ---- | -------------------------------------- |
| `coverage:not-started method:POST` | Map  | Endpoints with POST that nobody tested |
| `has:param path~export`            | Map  | Export endpoints that take parameters  |
| `role:admin status:2xx`            | Map  | What answered for the admin role       |

## Correct it

Automatic maps make mistakes, such as one endpoint for each user number. You can merge, split, rename and hide nodes, and undo each change. Your corrections stay when the map is built again.

## Compare and export

**Compare map versions** shows what was added, removed or changed between two dates. It is a quick way to see what a new release of the app brought.

**Export map** writes JSON, GraphML or an image. Known secrets are removed.

## When something goes wrong

| What you see                   | What to do                                                                     |
| ------------------------------ | ------------------------------------------------------------------------------ |
| Thousands of similar endpoints | Merge them, so that the changing part becomes a parameter                      |
| An endpoint is missing         | It was never recorded. Import the API description, or use that part of the app |
| A technology is wrong          | Open its evidence. A header can be misleading. Correct the node                |
