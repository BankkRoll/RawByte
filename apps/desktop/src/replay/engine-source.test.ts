import {
  Client,
  type Bridge,
  type ProjectId,
  type Request,
} from "@rawbyte/protocol"
import { afterEach, beforeEach, expect, it, vi } from "vitest"

import type { ApprovalSource } from "@/approval/source"
import { bytesOf } from "@/traffic/format/bytes"

import { engineReplay } from "./engine-source"
import { type Draft, SendRefused, type TabId } from "./source"
import { ReplayStore } from "./store"

const PROJECT: ProjectId = `prj_${"1".repeat(32)}`
const tabId = (digit: string): TabId => `rtb_${digit.repeat(32)}`

const approvals: ApprovalSource = {
  question: () => Promise.reject(new Error("not asked")),
  answer: () => Promise.reject(new Error("not asked")),
}

const draft: Draft = {
  message: bytesOf("GET / HTTP/1.1\r\n\r\n"),
  protocol: "http1",
  target: { scheme: "https", host: "a.test", port: 443 },
  server_name: { kind: "target" },
  identity: null,
  redirects: { follow: false, most: 10 },
  reuses_connection: true,
  fixes: { line_ends: true, head_end: true, host: true, content_length: true },
  is_raw: false,
  conversation: null,
}

const tab = (digit: string) => ({
  id: tabId(digit),
  group: null,
  name: null,
  color: null,
  ignored: [],
  versions: 0,
  start: {
    untrusted_content: { method: "GET", host: "a.test", path: "/" },
  },
})

const listOf = (...tabs: ReturnType<typeof tab>[]) => ({
  groups: [],
  tabs,
  active: null,
  limits: {
    message: 1,
    protocols: ["http1"],
    orders: ["sequence"],
    redirects: 1,
    group: 1,
  },
})

const reply = (data: unknown) => ({
  ok: true,
  summary: "Done.",
  data,
  objects: [],
  warnings: [],
  action: `act_${"2".repeat(32)}`,
  job: `run_${"3".repeat(32)}`,
})

function sourceOf(answer: (request: Request) => Promise<unknown>) {
  const listeners = new Set<(notice: unknown) => void>()
  const call = vi.fn(answer)
  const bridge: Bridge = {
    call,
    forecast: () => Promise.reject(new Error("not used")),
    state: () => new Promise(() => undefined),
    cancel: () => undefined,
    listen: (hear) => {
      listeners.add(hear)
      return Promise.resolve(() => listeners.delete(hear))
    },
  }
  const tell = (topic: string) => {
    for (const hear of listeners) hear({ event: { kind: "changed", topic } })
  }
  const source = engineReplay(new Client(bridge), PROJECT, approvals)
  return { source, call, tell }
}

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

it("never leaves out a part of the request that the engine cannot send", async () => {
  const { source, call } = sourceOf(() => Promise.reject(new Error("called")))
  const conversation = {
    kind: "websocket",
    keeps_timing: true,
    frames: [],
  } as const
  for (const wrong of [
    { ...draft, identity: "alice" },
    { ...draft, conversation },
  ]) {
    const { done } = source.send(tabId("1"), wrong, null, () => undefined)
    await expect(done).rejects.toBeInstanceOf(SendRefused)
  }
  expect(call).not.toHaveBeenCalled()
})

it("claims that nothing was sent only when the engine says so", async () => {
  const failure = (sent: string) => ({
    code: "out_of_scope",
    reason: "It is not included.",
    sent,
    retry: "unsafe",
    next: null,
  })
  let sent = "nothing"
  const { source } = sourceOf(() =>
    // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
    Promise.reject(failure(sent))
  )
  const send = () =>
    source
      .send(tabId("1"), draft, null, () => undefined)
      .done.catch((error: unknown) => error)
  expect(await send()).toMatchObject({ kind: "scope" })
  for (sent of ["unknown", "sent"]) {
    const error = await send()
    expect(error).not.toBeInstanceOf(SendRefused)
    expect(String(error)).toContain("may have reached the target")
  }
})

it("reads the list once for many changes, and tells the store about new rules", async () => {
  const { source, tell } = sourceOf(() => Promise.resolve(reply(listOf())))
  const [hear, hearRules] = [vi.fn(), vi.fn()]
  const stop = source.watch(hear, hearRules)
  await vi.advanceTimersByTimeAsync(10)
  for (const topic of ["replay", "replay", "traffic", "replay"]) tell(topic)
  await vi.advanceTimersByTimeAsync(1_000)
  expect(hear.mock.calls).toEqual([[null]])
  expect(hearRules).not.toHaveBeenCalled()
  tell("scope")
  expect(hearRules).toHaveBeenCalledTimes(1)
  tell("replay")
  stop()
  await vi.advanceTimersByTimeAsync(1_000)
  expect(hear).toHaveBeenCalledTimes(1)
})

it("an old list never takes back a request of this window, nor doubles it", async () => {
  const lists: ((value: unknown) => void)[] = []
  const { source } = sourceOf(({ command }) => {
    if (command === "replay.list") {
      return new Promise((resolve) => lists.push(resolve))
    }
    if (command === "replay.tab_create") {
      return Promise.resolve(reply({ tab: tab("2") }))
    }
    return new Promise(() => undefined)
  })
  const store = new ReplayStore(source)
  store.start()
  await vi.advanceTimersByTimeAsync(10)
  lists[0]?.(reply(listOf(tab("1"))))
  await vi.advanceTimersByTimeAsync(10)
  const ids = () => store.get().tabs.map(({ id }) => id)
  expect(ids()).toEqual([tabId("1")])

  // The engine answers with a list from before the new request.
  const loading = store.load()
  await vi.advanceTimersByTimeAsync(10)
  await store.create({ kind: "blank" })
  lists[1]?.(reply(listOf(tab("1"))))
  await vi.advanceTimersByTimeAsync(10)
  expect(ids()).toEqual([tabId("1"), tabId("2")])
  lists[2]?.(reply(listOf(tab("1"), tab("2"))))
  await loading
  expect(ids()).toEqual([tabId("1"), tabId("2")])

  // The list can also know the request before its own answer arrives.
  await store.create({ kind: "blank" })
  expect(ids()).toEqual([tabId("1"), tabId("2")])
  store.dispose()
})
