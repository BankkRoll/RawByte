---
title: Chain pack
description: All checks of the chain pack for smart contracts, price sources, bridges and off-chain services, run on a local copy only.
section: Packs
order: 7
---

The chain pack tests smart contracts and the services around them. It works on a **fork**, a local copy of the chain at a block that you choose. A public network is never changed.

:::facts

- **Tools** [Foundry](https://github.com/foundry-rs/foundry). Install it, or let Rawbyte download it after you agree. Slither is used for the static analysis
- **Node** One that you may use as the source of the fork. The pack only reads from it
- **Contract** Its source code, or its address if the source is verified

:::

On the fork, the pack sends transactions and shows state changes, token movements and calls.

## All 20 checks

The risk describes the test, not the severity of the weakness. [Packs](/docs/packs/overview/#risk) explains each level.

:::filter checks

### Contracts

The pack loads source, bytecode, interfaces, proxies and roles. It runs static analysis, fuzzing and tests of rules that must always hold.

| ID          | Check                  | What it finds                                                   | Proof                                      | Often mistaken for it            | Risk      |
| ----------- | ---------------------- | --------------------------------------------------------------- | ------------------------------------------ | -------------------------------- | --------- |
| `CHAIN-C01` | Access control         | Unauthorized caller reaches a protected function                | Fork transaction changes protected state   | Intended public function         | Fork only |
| `CHAIN-C02` | Initialization         | Contract or implementation can be initialized by another caller | Fork transaction gains control             | Implementation is safely locked  | Fork only |
| `CHAIN-C03` | Upgrade safety         | Upgrade path or storage layout is unsafe                        | Fork upgrade shows changed control or data | Unused proxy                     | Fork only |
| `CHAIN-C04` | Reentrancy             | External call can re-enter an unsafe state                      | Fork test breaks an invariant              | State updated first              | Fork only |
| `CHAIN-C05` | Accounting             | Balances, shares or debt become inconsistent                    | Minimal invariant failure                  | Rounding within documented limit | Fork only |
| `CHAIN-C06` | Rounding               | Repeated precision loss creates value                           | Net gain after costs on fork               | Dust below cost                  | Fork only |
| `CHAIN-C07` | Token behavior         | Fees, callbacks or unusual return values break assumptions      | Fork test with matching token              | Unsupported token is blocked     | Fork only |
| `CHAIN-C08` | Signature replay       | Signature works twice or in another context                     | Second fork action succeeds                | Nonce or domain prevents it      | Fork only |
| `CHAIN-C09` | Signature binding      | Important action fields are not signed                          | Changed field remains valid on fork        | Field is fixed elsewhere         | Fork only |
| `CHAIN-C10` | Arithmetic and casting | Conversion changes a security decision                          | Input reaches invalid fork state           | Unreachable range                | Fork only |
| `CHAIN-C14` | Governance             | Voting or delay control can be bypassed                         | Fork shows invalid approval                | Guardian blocks execution        | Fork only |
| `CHAIN-C16` | Denial of progress     | One user can block a required action                            | Fork state cannot continue                 | Administrator recovery exists    | Fork only |

### Price sources

It maps where prices come from, and simulates old, late or manipulated values.

| ID          | Check               | What it finds                                    | Proof                                   | Often mistaken for it      | Risk      |
| ----------- | ------------------- | ------------------------------------------------ | --------------------------------------- | -------------------------- | --------- |
| `CHAIN-C11` | Oracle freshness    | Old price is accepted                            | Fork action uses a price past its limit | Separate pause check       | Fork only |
| `CHAIN-C12` | Oracle manipulation | Low-cost market movement changes a trusted price | Fork result with cost and liquidity     | Time average prevents gain | Fork only |
| `CHAIN-C13` | Oracle scale        | Decimals or price direction are wrong            | Incorrect value from known input        | Adapter corrects it        | Fork only |

### Off-chain services and bridges

It reviews what a wallet is asked to sign, relayers, indexers, bridges and backend checks.

| ID          | Check             | What it finds                                              | Proof                      | Often mistaken for it             | Risk      |
| ----------- | ----------------- | ---------------------------------------------------------- | -------------------------- | --------------------------------- | --------- |
| `CHAIN-C15` | Bridge message    | Message can be forged, replayed or joined incorrectly      | Local two-chain simulation | Relayer performs final validation | Fork only |
| `CHAIN-C17` | Off-chain signing | Interface shows something different from the signed action | Decoded comparison         | Label difference only             | Passive   |
| `CHAIN-C18` | Indexer trust     | Backend acts on incomplete or changed chain data           | Local reorganization test  | Waits for safe confirmation       | Fork only |

### Solana

| ID          | Check                     | What it finds                                    | Proof                                 | Often mistaken for it          | Risk      |
| ----------- | ------------------------- | ------------------------------------------------ | ------------------------------------- | ------------------------------ | --------- |
| `CHAIN-C19` | Solana account checks     | Owner, signer or derived address is not verified | Local validator accepts wrong account | Framework constraint blocks it | Fork only |
| `CHAIN-C20` | Solana cross-program call | Program calls an untrusted target                | Local program receives the call       | Fixed program ID               | Fork only |

:::

## What it can never do

The pack never holds a private key with funds. It cannot send a transaction to a public network, and there is no setting to change that.

## Read the results

A gain on the fork has to survive the costs: fees, borrowed money and the liquidity that is really there. The pack shows them, so that you can judge if an attack would pay off.

A guardian or a time limit in another contract can also stop what works on the fork.
