---
title: API pack
description: All checks of the API pack for REST, GraphQL, gRPC and WebSocket, with what each one proves and what looks similar.
section: Packs
order: 3
---

The API pack compares what an API says about itself with what it does. It covers REST, GraphQL, gRPC and WebSocket.

## Before you start

- Import the OpenAPI file, the GraphQL schema or the `.proto` files, if you have them. The pack then finds endpoints that you did not visit.
- Add identities with different roles, and confirm which objects they own.
- Without a description, use the app or its client for a while. The pack learns the shape of the API from the traffic.

## Areas

| Area          | How the pack works                                                                                                                              |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| REST          | Compares the description with real traffic, and looks for routes, methods, versions and fields that are not documented                          |
| GraphQL       | Reads the schema, or rebuilds it from traffic if the server does not give it out. Checks access field by field, batches and the cost of queries |
| gRPC          | Uses reflection or your files, shows messages in readable form and tests streaming calls                                                        |
| WebSocket     | Records a conversation and repeats it as another account. Checks the origin and each message                                                    |
| Data exposure | Compares the fields in an answer with those that the interface shows                                                                            |

## All 20 checks

The risk describes the test, not the severity of the weakness. [Packs](/docs/packs/overview/#risk) explains each level.

| ID        | Check                    | What it finds                                          | Proof                                    | Often mistaken for it                | Risk    |
| --------- | ------------------------ | ------------------------------------------------------ | ---------------------------------------- | ------------------------------------ | ------- |
| `API-C01` | Specification drift      | Traffic differs from the documented API                | Recorded route, field or type mismatch   | Old specification supplied           | Passive |
| `API-C02` | Undocumented endpoint    | Reachable route is missing from the inventory          | Successful request and source            | Development-only response            | Low     |
| `API-C03` | Old version exposure     | Retired version still accepts requests                 | Same protected action works through it   | Read-only compatibility route        | Low     |
| `API-C04` | Method confusion         | Unexpected method changes access or behavior           | Verified behavior difference             | Framework returns a harmless success | Medium  |
| `API-C05` | Object access            | ID-bearing operation crosses ownership                 | Owned-account replay with content check  | Shared object                        | Medium  |
| `API-C06` | Property access          | Response or update exposes a restricted field          | Role comparison and saved state          | Field is public by design            | Medium  |
| `API-C07` | Function access          | Role reaches an administrative operation               | Verified action on test data             | Success wrapper contains denial      | High    |
| `API-C08` | GraphQL field access     | Restricted field resolves for the wrong role           | Direct field comparison                  | Field returns safe null              | Medium  |
| `API-C09` | GraphQL introspection    | Schema is available                                    | Schema result; informational alone       | Public API by design                 | Passive |
| `API-C10` | GraphQL cost             | Small request can cause excessive work                 | Small bounded cost trend                 | Cached response                      | Medium  |
| `API-C11` | GraphQL batching         | Batching avoids per-request controls                   | Small controlled comparison              | Combined limit applies later         | Medium  |
| `API-C12` | gRPC access              | Method lacks correct authorization                     | Role comparison                          | Gateway denial mapped as success     | Medium  |
| `API-C13` | gRPC reflection          | Service definitions are available                      | Method list; informational alone         | Public API by design                 | Passive |
| `API-C14` | WebSocket origin         | Untrusted site can open an authenticated connection    | Local test page receives private message | Connection opens without identity    | Medium  |
| `API-C15` | WebSocket message access | Message lacks per-action authorization                 | Two-identity replay                      | Server ignores after acknowledging   | Medium  |
| `API-C16` | Pagination limit         | Client can request excessive data                      | Small bounded size comparison            | Server caps silently                 | Low     |
| `API-C17` | Webhook authenticity     | Unsigned or replayed event is accepted                 | Test event changes state                 | Accepted then discarded              | High    |
| `API-C18` | API key scope            | Key can do more than intended                          | Restricted test key succeeds             | Key type was mislabeled              | Medium  |
| `API-C19` | Content-type confusion   | Alternate format avoids validation                     | Verified behavior difference             | Same validation error                | Medium  |
| `API-C20` | Excessive data           | Response contains fields the client should not receive | Role and interface comparison            | Fields are documented public data    | Passive |

## Read the results

- **An open GraphQL schema or gRPC reflection** is information, not a weakness by itself. Many public APIs show theirs on purpose.
- **A status of 200** says little. GraphQL and gRPC often report a refusal inside a successful answer. The pack looks at the content.
- **Cost checks** send small, limited queries and look at the trend. They do not try to take the service down.
