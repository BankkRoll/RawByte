/** Whether the interface can reach the engine, which owns traffic, storage and jobs. */
import * as React from "react"
import type { Client, Notice } from "@rawbyte/protocol"

import { engine } from "./client.ts"

/** What the interface knows about its connection to the engine. */
export type EngineStatus = "connected" | "connecting" | "disconnected"

/** Follows the state of one engine for as long as the page lives. */
export class StatusStore {
  readonly #client: Pick<Client, "watch"> | null
  readonly #listeners = new Set<() => void>()
  #status: EngineStatus
  #isWatching = false

  /** @param client The engine, or null when there is none. */
  constructor(client: Pick<Client, "watch"> | null) {
    this.#client = client
    this.#status = client ? "connecting" : "disconnected"
  }

  /** Reads the current status. */
  readonly get = (): EngineStatus => this.#status

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    if (this.#client && !this.#isWatching) {
      this.#isWatching = true
      this.#client.watch(this.#hear).catch(() => this.#set("disconnected"))
    }
    return () => {
      this.#listeners.delete(listener)
    }
  }

  readonly #hear = (notice: Notice): void => {
    if (!("state" in notice)) return
    const { state } = notice.state
    if (state === "ready") this.#set("connected")
    else this.#set(state === "connecting" ? "connecting" : "disconnected")
  }

  #set(status: EngineStatus): void {
    if (status === this.#status) return
    this.#status = status
    for (const listener of this.#listeners) listener()
  }
}

const store = new StatusStore(engine)

/** Replaces the status in the lab, which has no engine. Null follows the real one. */
export const EngineStatusContext = React.createContext<EngineStatus | null>(
  null
)

/** Reads the status of the engine, and draws the component again when it changes. */
export function useEngineStatus(): EngineStatus {
  const status = React.useSyncExternalStore(store.subscribe, store.get)
  return React.useContext(EngineStatusContext) ?? status
}
