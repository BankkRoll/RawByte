import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import { charsOf, checkDraft } from "@/gallery/replay/lab-message"
import {
  createMemoryReplay,
  draftOf,
  labTab,
} from "@/gallery/replay/memory-replay"
import { createMemorySource } from "@/gallery/traffic/memory-source"
import { bytesOf } from "@/traffic/format/bytes"

import { compareVersions } from "./compare-versions"
import { changeText, resultText, sentText } from "./names"
import type { Version, VersionId } from "./source"
import { ReplayStore } from "./store"
import { rowsOf } from "./version-tree"

const signal = new AbortController().signal
const ONE = labTab(1)
const ORDERS = "GET /v1/orders/1 HTTP/1.1\r\nHost: api.shop.test\r\n\r\n"

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

/** Lets delayed saves, checks and short sends finish. */
const settle = () => vi.advanceTimersByTimeAsync(2_000)

async function start(options: { versions?: number } = {}) {
  const lab = createMemoryReplay({
    traffic: createMemorySource({ count: 100 }),
    ...options,
  })
  const store = new ReplayStore(lab.replay)
  store.start()
  await settle()
  const work = store.work(ONE)
  await settle()
  return { ...lab, store, work }
}

const requestTo = (path: string) =>
  bytesOf(`GET ${path} HTTP/1.1\r\nHost: api.shop.test\r\n\r\n`)

const versionAt = (versions: readonly Version[], place: number) => {
  const version = versions.at(place)
  if (!version) throw new Error("no version")
  return version
}

describe("drafts", () => {
  it("are stored soon, and a new start finds everything after a crash", async () => {
    const { replay, store, work } = await start()
    const exact = Uint8Array.of(71, 0, 13, 10, 255, 10, 13)
    work.change({ message: exact, is_raw: true })
    expect(work.get().save.status).toBe("waiting")
    await settle()
    expect(work.get().save.status).toBe("saved")
    // The old store is never told to stop, as in a crash.
    const again = new ReplayStore(replay)
    again.start()
    await settle()
    const found = again.work(ONE)
    await settle()
    expect(found.get().draft?.message).toEqual(exact)
    expect(again.get().tabs.map(({ name }) => name)).toEqual(
      store.get().tabs.map(({ name }) => name)
    )
    expect(again.get().groups).toEqual(store.get().groups)
  })

  it("typing while a save runs is saved as well", async () => {
    const { replay, work } = await start()
    work.change({ message: bytesOf("first") })
    void work.flush()
    work.change({ message: bytesOf("second") })
    // Sooner than the pause after typing: whoever waits for the flush needs the newest draft.
    await vi.advanceTimersByTimeAsync(20)
    expect(replay.stored(ONE).message).toBe("second")
    expect(work.get().save.status).toBe("saved")
  })

  it("a failed save says so and can be tried again", async () => {
    const { replay, work } = await start()
    replay.fail("save", "The disk is full.")
    work.change({ message: bytesOf("kept") })
    await settle()
    expect(work.get().save).toMatchObject({
      status: "failed",
      reason: "The disk is full.",
    })
    work.retrySave()
    await settle()
    expect(replay.stored(ONE).message).toBe("kept")
  })

  it("never overwrites the draft of another window", async () => {
    const { replay, work } = await start()
    replay.interfere(ONE, "theirs")
    work.change({ message: bytesOf("mine") })
    await settle()
    expect(work.get().save).toMatchObject({ isConflict: true })
    work.change({ message: bytesOf("mine again") })
    await settle()
    expect(replay.stored(ONE).message).toBe("theirs")
    await wait(work.settle("this"))
    expect(replay.stored(ONE).message).toBe("mine again")

    replay.interfere(ONE, "theirs")
    work.change({ message: bytesOf("mine") })
    await settle()
    void work.settle("other")
    await settle()
    expect(charsOf(work.get().draft?.message ?? new Uint8Array())).toBe(
      "theirs"
    )
    expect(work.get().save.status).toBe("saved")
  })

  it("undo joins quick edits of one field and keeps the others apart", async () => {
    const { work } = await start()
    const first = work.get().draft
    work.change({ message: bytesOf("a") }, "message")
    work.change({ message: bytesOf("ab") }, "message")
    work.change({ identity: "ide_admin" }, "identity")
    work.undo()
    expect(work.get().draft).toMatchObject({ identity: null })
    work.undo()
    expect(work.get().draft).toBe(first)
    expect(work.get().canUndo).toBe(false)
    work.redo()
    work.redo()
    expect(work.get().draft).toMatchObject({ identity: "ide_admin" })
  })
})

describe("sending", () => {
  it("sends the bytes on screen, untouched in raw mode", async () => {
    const { replay, work } = await start()
    const message = Uint8Array.from({ length: 256 }, (_, byte) => byte)
    work.change({ message, is_raw: true })
    void work.send()
    await settle()
    expect(replay.received).toEqual([charsOf(message)])
  })

  it("shows no answer of an earlier draft", async () => {
    const { work } = await start()
    expect(work.get().check.value?.decision.verdict).toBe("allowed")
    work.change({ target: { scheme: "https", host: "evil.test", port: 443 } })
    expect(work.get().check.value).toBeNull()
    await settle()
    expect(work.get().check.value?.decision.verdict).toBe("blocked")
  })

  it("ignores an answer that comes after the next question", async () => {
    const { replay } = await start()
    const { check } = replay
    const answers: (() => void)[] = []
    // An engine may answer although it was told to stop.
    replay.check = (draft) =>
      new Promise((resolve) => {
        answers.push(() => {
          void check(draft, signal).then(resolve)
        })
      })
    const store = new ReplayStore(replay)
    const work = store.work(ONE)
    await settle()
    work.change({ target: { scheme: "https", host: "evil.test", port: 443 } })
    await settle()
    const [old, latest] = answers.slice(-2)
    latest?.()
    await settle()
    old?.()
    await settle()
    expect(work.get().check.value?.decision.verdict).toBe("blocked")
  })

  it("makes a version of every send, and a branch from an earlier one", async () => {
    const { work } = await start()
    work.change({ message: requestTo("/v1/orders/1") })
    void work.send()
    await settle()
    work.change({ message: requestTo("/v1/orders/2") })
    void work.send()
    await settle()
    const [one, two] = work.get().versions
    expect(two?.parent).toBe(one?.id)
    expect(work.get().base).toBe(two?.id)

    const draft = work.get().draft
    work.show(one?.id ?? null)
    await settle()
    void work.send()
    await settle()
    const third = versionAt(work.get().versions, 2)
    expect(third.parent).toBe(one?.id)
    expect(third.branch).not.toBe(one?.branch)
    expect(changeText(third)).toBe("unchanged")
    expect(work.get().shown?.id).toBe(third.id)
    expect(work.get().draft).toBe(draft)

    if (!one) throw new Error("no version")
    work.restore(one.id, draftOf(requestTo("/v1/orders/1")))
    expect(work.get()).toMatchObject({ base: one.id, shown: null })
    work.undo()
    expect(work.get()).toMatchObject({ base: two?.id, draft })
  })

  it("keeps failed and cancelled sends and says what had left", async () => {
    const { work } = await start()
    const send = async (path: string) => {
      work.change({ message: requestTo(path) })
      void work.send()
      await settle()
      return versionAt(work.get().versions, -1)
    }
    const refused = await send("/refused")
    expect(refused.outcome).toBe("failed")
    expect(sentText(refused.sent)).toBe("No byte reached the network.")
    const dropped = await send("/drop")
    expect(sentText(dropped.sent)).toMatch(/^Between .* left\./)
    work.change({ message: requestTo("/slow") })
    void work.send()
    await vi.advanceTimersByTimeAsync(200)
    expect(work.get().run).not.toBeNull()
    void work.send()
    work.cancel()
    await settle()
    const cancelled = versionAt(work.get().versions, -1)
    expect([cancelled.number, cancelled.outcome]).toEqual([3, "cancelled"])
    expect(sentText(cancelled.sent)).toMatch(/^The whole request left/)
    expect(work.get().run).toBeNull()
  })

  it("makes no version of what was refused, and keeps the draft", async () => {
    const { replay, work } = await start()
    const refuse = async (change: Parameters<typeof work.change>[0]) => {
      work.change(change)
      void work.send()
      await settle()
      return work.get().refusal?.kind
    }
    const target = { scheme: "https", host: "evil.test", port: 443 } as const
    expect(await refuse({ target })).toBe("scope")
    work.undo()
    expect(await refuse({ message: requestTo("/{{nobody}}") })).toBe("variable")
    replay.fail("send", "The engine stopped.")
    expect(await refuse({ message: bytesOf(ORDERS) })).toBe("failed")
    expect(work.get().versions).toEqual([])
    expect(replay.received).toEqual([])
    expect(charsOf(work.get().draft?.message ?? new Uint8Array())).toBe(ORDERS)
  })

  it("asks first when the gate says so, and a no sends nothing", async () => {
    const { replay, work } = await start()
    work.change({ message: bytesOf(ORDERS.replace("GET", "DELETE")) })
    const ask = async () => {
      void work.send()
      await settle()
      const approval = work.get().run?.approval
      if (!approval) throw new Error("nothing was asked")
      return approval.id
    }
    await replay.approvals.answer(await ask(), {
      choice: "deny",
      message: null,
    })
    await settle()
    expect(work.get().refusal?.kind).toBe("declined")
    expect(replay.received).toEqual([])

    const id = await ask()
    const { fingerprint } = await replay.approvals.question(id, "once")
    await replay.approvals.answer(id, { choice: "once", fingerprint })
    await settle()
    expect(work.get().versions).toHaveLength(1)

    await ask()
    work.cancel()
    await settle()
    expect(work.get().versions).toHaveLength(1)
    expect(work.get().run).toBeNull()
  })

  it("checks every redirect again", async () => {
    const { work } = await start()
    work.change({ redirects: { follow: true, most: 5 } })
    work.change({ message: requestTo("/redirect") })
    void work.send()
    await settle()
    const inside = versionAt(work.get().versions, -1)
    expect(inside.hops.map(({ status }) => status)).toEqual([302, 200])
    work.change({ message: requestTo("/redirect-out") })
    void work.send()
    await settle()
    const outside = versionAt(work.get().versions, -1)
    expect(outside.hops.at(-1)).toMatchObject({
      exchange: null,
      blocked: "No rule includes this host.",
    })
    expect(resultText(outside)).toBe("blocked")
  })

  it("survives an end of the store while it sends", async () => {
    const { replay, store, work } = await start()
    work.change({ message: requestTo("/v1/orders/5") })
    const heard = vi.fn()
    store.subscribe(heard)
    void work.send()
    store.dispose()
    heard.mockClear()
    await settle()
    expect(heard).not.toHaveBeenCalled()
    expect(replay.stored(ONE).message).toContain("/v1/orders/5")
  })
})

describe("the list", () => {
  it("makes, moves, closes and reopens requests", async () => {
    const { replay, store } = await start()
    const { id } = await wait(store.create({ kind: "blank" }, "rgr_1"))
    expect(store.get().active).toEqual({ kind: "tab", id })
    await wait(store.moveTab(id, null, ONE))
    expect(store.get().tabs[0]?.id).toBe(id)
    await wait(store.close(id))
    expect(store.get().active).toEqual({ kind: "tab", id: ONE })
    await wait(store.reopen(id))
    expect(store.get().tabs[0]?.id).toBe(id)
    await wait(store.removeGroup("rgr_1"))
    expect(store.get().tabs.every(({ group }) => group === null)).toBe(true)
    expect((await wait(replay.load(signal))).active).toBe(id)
  })

  it("copies what is on screen when a request is duplicated", async () => {
    const { replay, store, work } = await start()
    work.change({ message: bytesOf("not stored yet") })
    const { id } = await wait(store.create({ kind: "tab", id: ONE }))
    expect(replay.stored(id).message).toBe("not stored yet")
  })

  it("leaves braces of a captured request as text", async () => {
    const { replay, store, work } = await start()
    work.change({
      message: bytesOf("GET /{{evil}} HTTP/1.1\r\n\r\n"),
      is_raw: true,
    })
    void work.send()
    await settle()
    const [exchange] = versionAt(work.get().versions, 0).hops
    if (!exchange?.exchange) throw new Error("nothing was stored")
    const own = store.source.createTab(
      { kind: "exchange", id: "exc_0000000034" },
      null
    )
    await settle()
    await own
    const { message } = checkDraft(
      draftOf(bytesOf("GET /\\{{evil}} HTTP/1.1\r\n\r\n"))
    )
    expect(charsOf(message?.bytes ?? new Uint8Array())).toContain("/{{evil}}")
    expect(replay.received[0]).toContain("/{{evil}}")
  })

  it("hears of versions that others sent", async () => {
    const { replay, work } = await start()
    void replay.sendElsewhere(ONE)
    await settle()
    expect(work.get().versions).toHaveLength(1)
  })

  it("says when the list cannot be read and reads it again", async () => {
    const { replay } = createMemoryReplay({
      traffic: createMemorySource({ count: 1 }),
    })
    replay.fail("load", "The project is locked.")
    const store = new ReplayStore(replay)
    store.start()
    await settle()
    expect(store.get()).toMatchObject({
      status: "failed",
      error: "The project is locked.",
    })
    void store.load()
    await settle()
    expect(store.get().status).toBe("ready")
  })
})

describe("groups", () => {
  it("show count and verdict first, and send in the planned order", async () => {
    const { replay, store } = await start()
    store.openGroup("rgr_1")
    await settle()
    const plan = () => store.get().plans.get("rgr_1")
    expect(plan()?.check).toMatchObject({ requests: 2, most_requests: 2 })
    expect(replay.received).toEqual([])
    const [first, second] = plan()?.tabs ?? []
    if (!first || !second) throw new Error("no group")
    store.work(first)
    await settle()
    store.work(first).change({ redirects: { follow: true, most: 3 } })
    store.planGroup("rgr_1", { tabs: [second, first] })
    await settle()
    expect(plan()?.check).toMatchObject({ requests: 2, most_requests: 5 })
    void store.sendGroup("rgr_1")
    // The run goes on while something else is open.
    store.open(ONE)
    await settle()
    expect(replay.received).toHaveLength(2)
    expect([...(plan()?.results.keys() ?? [])]).toEqual([second, first])
    expect(store.work(first).get().versions).toHaveLength(1)
  })

  it("send nothing when a person declines", async () => {
    const { replay, store } = await start()
    store.openGroup("rgr_1")
    const [first] = store.get().plans.get("rgr_1")?.tabs ?? []
    if (!first) throw new Error("no group")
    store.work(first)
    await settle()
    store.work(first).change({
      message: bytesOf(ORDERS.replace("GET", "DELETE")),
    })
    await settle()
    void store.sendGroup("rgr_1")
    await settle()
    const id = store.get().plans.get("rgr_1")?.run?.approval?.id
    if (!id) throw new Error("nothing was asked")
    await replay.approvals.answer(id, { choice: "deny", message: null })
    await settle()
    expect(store.get().plans.get("rgr_1")).toMatchObject({
      run: null,
      refusal: { kind: "declined" },
    })
    expect(replay.received).toEqual([])
  })

  it("stop before the next request and say what was not sent", async () => {
    const { replay, store } = await start()
    store.openGroup("rgr_1")
    const [first, second] = store.get().plans.get("rgr_1")?.tabs ?? []
    if (!first || !second) throw new Error("no group")
    store.work(first)
    await settle()
    store.work(first).change({ message: requestTo("/slow") })
    await settle()
    void store.sendGroup("rgr_1")
    await vi.advanceTimersByTimeAsync(200)
    store.cancelGroup("rgr_1")
    await settle()
    const plan = store.get().plans.get("rgr_1")
    expect(plan?.run).toBeNull()
    expect(plan?.results.get(first)?.version?.outcome).toBe("cancelled")
    expect(plan?.results.get(second)?.refused).toBe("The group was stopped.")
    expect(replay.received).toEqual([])
  })
})

it("compares two versions in status, time, size, headers and bodies", async () => {
  const { traffic, work } = await start()
  for (const path of ["/v1/orders/1", "/v1/orders/missing"]) {
    work.change({ message: requestTo(path) })
    void work.send()
    await settle()
  }
  const [one, two] = work.get().versions
  if (!one || !two) throw new Error("no versions")
  const { differences } = await wait(compareVersions(traffic, one, two, signal))
  const keys = differences.map(({ key }) => key)
  expect(keys[0]).toBe("status")
  expect(keys).toEqual(
    expect.arrayContaining([
      "status",
      "duration",
      "size",
      "path",
      "header:date",
      "body:response",
    ])
  )
  expect(new Set(keys).size).toBe(keys.length)
})

describe("the tree of versions", () => {
  it("puts branches below the version where they begin", async () => {
    const { work } = await start({ versions: 160 })
    const { versions } = work.get()
    const rows = rowsOf(versions, new Set())
    expect(rows).toHaveLength(160)
    const at = (id: VersionId) => rows.findIndex((row) => row.version.id === id)
    for (const [place, row] of rows.entries()) {
      const { parent } = row.version
      if (parent !== null) expect(at(parent)).toBeLessThan(place)
    }
    const branch = rows.find(({ startsBranch, depth }) => startsBranch && depth)
    expect(branch?.version.parent).toBe("rvr_1_69")
    const hidden = rowsOf(versions, new Set<VersionId>(["rvr_1_69"]))
    expect(hidden.length).toBeLessThan(160)
    expect(hidden.some(({ version }) => version.number === 100)).toBe(false)
  })

  it("lists 10,000 versions quickly, also when each one starts a branch", async () => {
    const { work } = await start({ versions: 10_000 })
    const { versions, hasAllVersions } = work.get()
    expect(hasAllVersions).toBe(true)
    const deep = versions.map((version, index): Version => ({
      ...version,
      branch: `rbr_${index}`,
    }))
    vi.useRealTimers()
    const begun = performance.now()
    expect(rowsOf(versions, new Set())).toHaveLength(10_000)
    expect(rowsOf(deep, new Set())).toHaveLength(10_000)
    expect(performance.now() - begun).toBeLessThan(500)
  })
})

/** Waits for something that needs the timers to go on. */
async function wait<Value>(work: Promise<Value>): Promise<Value> {
  await settle()
  return work
}
