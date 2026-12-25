import type { Notice } from "@rawbyte/protocol"
import { expect, it, vi } from "vitest"

import { StatusStore } from "./status.ts"

/** An engine that says what the test wants. */
function fakeEngine() {
  let hear: (notice: Notice) => void = () => undefined
  const watch = vi.fn((listener: (notice: Notice) => void) => {
    hear = listener
    return Promise.resolve(() => undefined)
  })
  return { watch, say: (notice: Notice) => hear(notice) }
}

it("is disconnected without an engine", () => {
  const store = new StatusStore(null)
  store.subscribe(() => undefined)
  expect(store.get()).toBe("disconnected")
})

it("follows the engine, and tells about changes only", () => {
  const engine = fakeEngine()
  const store = new StatusStore(engine)
  const listener = vi.fn()
  store.subscribe(listener)
  store.subscribe(() => undefined)
  expect(engine.watch).toHaveBeenCalledTimes(1)
  expect(store.get()).toBe("connecting")

  engine.say({ state: { state: "ready" } })
  expect(store.get()).toBe("connected")
  engine.say({ state: { state: "ready" } })
  engine.say({ event: { kind: "missed", count: 1 } })
  expect(store.get()).toBe("connected")
  expect(listener).toHaveBeenCalledTimes(1)

  engine.say({ state: { state: "failed", reason: "It does not start." } })
  expect(store.get()).toBe("disconnected")
  engine.say({ state: { state: "connecting" } })
  expect(store.get()).toBe("connecting")
  engine.say({ state: { state: "closed" } })
  expect(store.get()).toBe("disconnected")
})

it("is disconnected when the app does not answer", async () => {
  const store = new StatusStore({
    watch: () => Promise.reject(new Error("no")),
  })
  store.subscribe(() => undefined)
  await vi.waitFor(() => expect(store.get()).toBe("disconnected"))
})
