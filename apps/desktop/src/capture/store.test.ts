import { afterEach, describe, expect, it, vi } from "vitest"

import {
  createMemoryCapture,
  type MemoryCapture,
} from "@/gallery/capture/memory-capture"
import { bytesOf, textOf } from "@/traffic/format/bytes"

import { wrongLength } from "./length"
import { CaptureStore, isHolding, NOTHING_HELD } from "./store"

const HOLD = { ...NOTHING_HELD, requests: true }

let stores: CaptureStore[] = []
afterEach(() => {
  for (const store of stores) store.dispose()
  stores = []
})

/** A running proxy with these items waiting, and the store that follows it. */
async function waiting(
  ...names: Parameters<MemoryCapture["arrive"]>[0][]
): Promise<{ source: MemoryCapture; store: CaptureStore }> {
  const source = createMemoryCapture({ isRunning: true })
  const store = new CaptureStore(source)
  stores.push(store)
  store.start()
  await store.refresh()
  await store.hold({ ...HOLD, responses: true, messages: true, outside: true })
  for (const name of names) source.arrive(name)
  await store.refresh()
  return { source, store }
}

const numbers = (store: CaptureStore) =>
  store.get().items.map(({ item }) => item)

describe("the proxy", () => {
  it("starts, stops and says what failed", async () => {
    const source = createMemoryCapture({})
    const store = new CaptureStore(source)
    stores.push(store)
    store.start()
    await store.refresh()
    expect(store.get()).toMatchObject({ phase: "ready", proxy: null })

    const started = store.startProxy(9_000)
    expect(store.get().work).toBe("starting")
    await started
    expect(store.get()).toMatchObject({
      work: null,
      proxy: { address: "127.0.0.1:9000" },
    })

    source.fault = "stop"
    await expect(store.stopProxy()).rejects.toThrow()
    expect(store.get()).toMatchObject({ work: null })
    expect(store.get().proxy).not.toBeNull()
    source.fault = null
    await store.stopProxy()
    expect(store.get().proxy).toBeNull()
  })

  it("shows a failed reading, and recovers with the next one", async () => {
    const { source, store } = await waiting()
    source.fault = "state"
    await store.refresh()
    expect(store.get().phase).toBe("failed")
    source.fault = null
    await store.refresh()
    expect(store.get()).toMatchObject({ phase: "ready", error: null })
  })

  it("reads once more for many changes during one reading", async () => {
    const { source, store } = await waiting()
    const read = vi.spyOn(source, "state")
    for (let count = 0; count < 50; count += 1) void store.refresh()
    await store.refresh()
    expect(read.mock.calls.length).toBeLessThanOrEqual(2)
  })

  it("changes nothing after it was disposed", async () => {
    const { source, store } = await waiting("request")
    store.dispose()
    const before = store.get()
    source.arrive("request")
    await store.refresh()
    expect(store.get()).toBe(before)
  })
})

describe("decisions", () => {
  it("sends an item unchanged, and a changed one with its bytes", async () => {
    const { source, store } = await waiting("request", "response")
    await store.forward(1)
    store.open(2, bytesOf("old"), false)
    store.write(2, bytesOf("new"), true)
    await store.forward(2)
    expect(source.decisions).toEqual(["forward 1", "edit 2", "new"])
  })

  it("goes on with the next item after a decision", async () => {
    const { store } = await waiting("request", "response", "message")
    store.choose(2)
    const done = store.drop(2)
    expect(numbers(store)).toEqual([1, 3])
    expect(store.get().active).toBe(3)
    await done
    await store.refresh()
    expect(numbers(store)).toEqual([1, 3])
  })

  it("chooses nothing in place of an item that went away by itself", async () => {
    const { source, store } = await waiting("request", "response")
    expect(store.get().active).toBe(1)
    source.leave(1)
    await store.refresh()
    expect(store.get()).toMatchObject({ active: null, hasLost: true })
    store.choose(2)
    expect(store.get()).toMatchObject({ active: 2, hasLost: false })
  })

  it("decides an item only once", async () => {
    const { source, store } = await waiting("request")
    const [, second] = await Promise.all([store.forward(1), store.drop(1)])
    expect(second).toBeNull()
    expect(source.decisions).toEqual(["forward 1"])
  })

  it("brings an item and its changes back when the decision fails", async () => {
    const { source, store } = await waiting("request")
    store.open(1, bytesOf("old"), false)
    store.write(1, bytesOf("new"), true)
    source.fault = "decide"
    await expect(store.forward(1)).rejects.toThrow()
    expect(store.get().active).toBe(1)
    const draft = store.get().drafts.get(1)
    expect(draft && textOf(draft.bytes)).toBe("new")
    source.fault = null
    await store.forward(1)
    expect(source.decisions).toEqual(["edit 1", "new"])
  })

  it("says that an item was gone", async () => {
    const { source, store } = await waiting("request")
    source.isLate = true
    expect(await store.forward(1)).toEqual({ decided: 0, gone: 1 })
  })

  it("forgets everything of a run that is over", async () => {
    const { source, store } = await waiting("request")
    store.open(1, bytesOf("old"), false)
    await source.stop()
    await source.start(null)
    await store.refresh()
    expect(store.get()).toMatchObject({ items: [], active: null })
    expect(store.get().drafts.size).toBe(0)
    expect(await store.forward(1)).toMatchObject({ decided: 0 })
  })

  it("forwards all with their changes, but no unfinished answer", async () => {
    const { source, store } = await waiting("request", "request", "request")
    store.open(1, bytesOf("old"), false)
    store.write(1, bytesOf("new"), true)
    store.open(2, bytesOf("old"), false)
    store.setPurpose(2, "answer", bytesOf("half"))
    await store.forwardAll()
    await store.refresh()
    expect(source.decisions.toSorted()).toEqual(["edit 1", "forward 3", "new"])
    expect(numbers(store)).toEqual([2])
  })

  it("answers in place of the server", async () => {
    const { source, store } = await waiting("request")
    store.open(1, bytesOf("old"), false)
    store.setPurpose(1, "answer", bytesOf("HTTP/1.1 204 x\r\n\r\n"))
    await store.forward(1)
    expect(source.decisions).toEqual(["answer 1", "HTTP/1.1 204 x\r\n\r\n"])
  })

  it("undoes and repeats changes", async () => {
    const { store } = await waiting("request")
    store.open(1, bytesOf("a"), false)
    store.write(1, bytesOf("ab"), true)
    store.write(1, bytesOf("abc"), true)
    const text = () => textOf(store.get().drafts.get(1)?.bytes ?? bytesOf("?"))
    store.step(1, "undo")
    expect(text()).toBe("ab")
    store.step(1, "undo")
    store.step(1, "undo")
    expect(text()).toBe("a")
    store.step(1, "redo")
    expect(text()).toBe("ab")
  })
})

describe("switches", () => {
  it("asks before it lets go of something that waits", async () => {
    const { source, store } = await waiting("request", "response")
    await store.toggle()
    expect(store.get().asksAbout).toEqual(NOTHING_HELD)
    expect(source.decisions).toEqual([])
    store.keepHolding()
    expect(numbers(store)).toEqual([1, 2])

    await store.toggle()
    await store.hold(NOTHING_HELD, "drop")
    expect(source.decisions).toEqual(["drop 1", "drop 2"])
    expect(store.get().asksAbout).toBeNull()
  })

  it("asks when something arrives at the last moment", async () => {
    const { source, store } = await waiting()
    source.arrive("request")
    await store.toggle()
    expect(store.get().asksAbout).toEqual(NOTHING_HELD)
    expect(source.decisions).toEqual([])
  })

  it("turns on again what was on before", async () => {
    const { store } = await waiting()
    const before = store.get().proxy?.switches
    await store.toggle()
    const off = store.get().proxy?.switches
    expect(off && isHolding(off)).toBe(false)
    await store.toggle()
    expect(store.get().proxy?.switches).toEqual(before)
  })

  it("holds responses when somebody wants to edit one", async () => {
    const { source, store } = await waiting("request")
    await store.hold(HOLD)
    await store.editResponse(1)
    await store.refresh()
    expect(source.decisions).toEqual(["forward 1"])
    expect(store.get().proxy?.switches.responses).toBe(true)
  })
})

describe("the length of a body", () => {
  const fixed = (text: string) => {
    const wrong = wrongLength(bytesOf(text))
    return wrong && textOf(wrong.fixed)
  }
  it("is corrected without another change", () => {
    expect(
      fixed("POST / HTTP/1.1\r\nContent-Length: 3\r\nA: b\r\n\r\nh\u00e9llo")
    ).toBe("POST / HTTP/1.1\r\nContent-Length: 6\r\nA: b\r\n\r\nh\u00e9llo")
    expect(fixed(":status: 200\r\ncontent-length:0\r\n\r\nab")).toBe(
      ":status: 200\r\ncontent-length:2\r\n\r\nab"
    )
  })
  it.each([
    ["right", "GET / HTTP/1.1\r\nContent-Length: 2\r\n\r\nab"],
    ["missing", "GET / HTTP/1.1\r\nA: b\r\n\r\nab"],
    [
      "repeated",
      "GET / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 9\r\n\r\nab",
    ],
    ["no number", "GET / HTTP/1.1\r\nContent-Length: +1\r\n\r\nab"],
    [
      "chunked",
      "GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\nContent-Length: 1\r\n\r\nab",
    ],
    [
      "in the body",
      "GET / HTTP/1.1\r\nA: b\r\n\r\nx\r\nContent-Length: 1\r\n\r\n",
    ],
    ["without an end", "GET / HTTP/1.1\r\nContent-Length: 1\r\n"],
  ])("is left alone when it is %s", (_, text) => {
    expect(fixed(text)).toBeNull()
  })
})
