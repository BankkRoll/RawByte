import {
  Client,
  type Bridge,
  type FoundRow,
  type Request,
} from "@rawbyte/protocol"
import { describe, expect, it, vi } from "vitest"

import type { SearchRequest } from "@/traffic/source"
import { createTrafficSource } from "./traffic-source"

const project = `prj_${"1".repeat(32)}` as const
const exchange = `exc_${"2".repeat(32)}` as const
const action = `act_${"3".repeat(32)}` as const

const untrusted = <Value>(value: Value) => ({ untrusted_content: value })

function reply(data: unknown, more: object = {}) {
  return {
    ok: true,
    summary: "Done.",
    data,
    objects: [],
    warnings: [],
    action,
    job: `run_${"4".repeat(32)}`,
    ...more,
  }
}

const row: FoundRow = {
  id: exchange,
  started: 1,
  changed: 1,
  actor: { kind: "user", name: null },
  duration_ms: 3,
  port: 443,
  status: 200,
  request_size: 0,
  response_size: 5,
  has_credentials: false,
  color: null,
  tags: [],
  notes: 0,
  traffic: untrusted({
    scheme: "https",
    host: "app.example",
    method: "GET",
    path: "/",
    query: null,
    request_type: null,
    response_type: null,
    redirect: null,
    title: null,
    grpc_method: null,
  }),
  context: untrusted({
    number: 7,
    source: "browser",
    identity: null,
    in_scope: true,
  }),
}

const page = {
  rows: [row],
  total: { count: 1, is_exact: true },
  newest_first: true,
  indexing: false,
  unreadable: [],
}

function connect(answer: (request: Request) => unknown) {
  const call = vi.fn<Bridge["call"]>((request) =>
    Promise.resolve(answer(request))
  )
  const cancel = vi.fn<Bridge["cancel"]>()
  const listeners = new Set<(notice: unknown) => void>()
  const bridge: Bridge = {
    call,
    cancel,
    forecast: () => Promise.reject(new Error("not used")),
    state: () => Promise.resolve({ state: { state: "connecting" } }),
    listen: (hear) => {
      listeners.add(hear)
      return Promise.resolve(() => listeners.delete(hear))
    },
  }
  return {
    source: createTrafficSource(new Client(bridge), project),
    call,
    cancel,
    listeners,
    tell: (notice: unknown) => listeners.forEach((hear) => hear(notice)),
  }
}

const search: SearchRequest = {
  query: "status:200",
  sort: { field: "host", descending: true },
  cursor: null,
  skip: 0,
  limit: 200,
}

const { signal } = new AbortController()

describe("search", () => {
  it("names the project and keeps the engine's cursor and context", async () => {
    const { source, call } = connect(() => reply(page, { next_cursor: "here" }))
    const found = await source.search(search, signal)
    expect(call.mock.calls[0]?.[0]).toMatchObject({
      command: "traffic.search",
      project,
      input: { ...search, count: true },
    })
    expect(found).toMatchObject({ next_cursor: "here", total: 1 })
    expect(found.rows[0]?.context.number).toBe(7)
  })

  it("never shows a lower bound as the total", async () => {
    const total = { count: 900_000, is_exact: false }
    const { source } = connect(() => reply({ ...page, total }))
    const found = await source.search(search, signal)
    expect(found.total).toBeNull()
    expect(found.next_cursor).toBeNull()
  })

  it.each([{ cursor: "here" }, { skip: 200 }])(
    "counts only for the first page, not with %o",
    async (place) => {
      const { source, call } = connect(() => reply({ ...page, total: null }))
      await source.search({ ...search, ...place }, signal)
      expect(call.mock.calls[0]?.[0].input).toMatchObject({ count: false })
    }
  )

  it("drops an answer that arrives after it was stopped", async () => {
    let answer: (value: unknown) => void = () => undefined
    const { source, call, cancel } = connect(
      () => new Promise((resolve) => (answer = resolve))
    )
    const controller = new AbortController()
    const settled = vi.fn()
    const result = source
      .search(search, controller.signal)
      .then(settled, (error: unknown) => error)
    await vi.waitFor(() => expect(call).toHaveBeenCalledOnce())
    controller.abort()
    answer(reply(page))
    expect(await result).toBeInstanceOf(DOMException)
    expect(settled).not.toHaveBeenCalled()
    expect(cancel).toHaveBeenCalledOnce()
  })

  it("fails with a message that can be shown", async () => {
    const { source } = connect(() =>
      // The backend rejects with plain data and not with an Error object.
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      Promise.reject({
        code: "conflict",
        reason: "The project was closed.",
        sent: "nothing",
        retry: "pointless",
        next: null,
      })
    )
    await expect(source.search(search, signal)).rejects.toThrow(
      "The project was closed."
    )
  })
})

describe("one exchange", () => {
  it("reads nothing from a message that is not there", async () => {
    const { source } = connect(() =>
      reply({
        row: Object.fromEntries(
          Object.entries(row).filter(([name]) => name !== "context")
        ),
        request: null,
        response: null,
        sent: null,
        delivered: null,
        notes: [],
        evidence: [],
        body: null,
      })
    )
    const part = {
      side: "response",
      offset: 5,
      length: 9,
      decoded: true,
    } as const
    expect(await source.read(exchange, part, signal)).toMatchObject({
      offset: 5,
      length: 0,
      more: false,
    })
  })

  const text = {
    protocol: null,
    ip: null,
    process: null,
    device: null,
    referrer: null,
    imported: [],
    tls: null,
    failure: null,
    interim: [],
    trailers: [],
    outside: null,
    redirects: [
      { id: null, status: null, url: null },
      { id: exchange, status: 200, url: "https://app.example/" },
    ],
  }
  const details = {
    is_encrypted: null,
    is_reused: null,
    outcome: null,
    timings: null,
    traffic: untrusted(text),
  }
  const detailsOf = (data: unknown) =>
    connect(() => reply(data)).source.details(exchange, signal)

  it("keeps apart what is unknown and what is not there", async () => {
    const unknown = await detailsOf(details)
    expect(unknown).toMatchObject({ is_encrypted: null, tls: null })
    expect(unknown.timings).toBeNull()
    expect(unknown.redirects).toHaveLength(2)
    const reused = await detailsOf({ ...details, is_reused: true })
    expect(reused.timings).toMatchObject({ reused: true, connected: null })
  })

  it("names a certificate without a subject by its hosts", async () => {
    const tls = {
      version: "1.3",
      cipher: null,
      key_exchange: null,
      protocol: null,
      sent_name: null,
      subject: "",
      names: ["app.example", "*.app.example"],
      issuer: null,
      valid_from: null,
      valid_until: null,
      problems: ["expired"],
      accepted_by_choice: true,
    }
    const traffic = untrusted({ ...text, tls })
    const shown = await detailsOf({ ...details, traffic })
    expect(shown.tls).toMatchObject({
      subject: "app.example, *.app.example",
      sent_name: null,
      problems: ["expired"],
    })
  })

  it("says that there may be more when not everything was searched", async () => {
    const { source, call } = connect(() =>
      reply({ matches: [], more: false, is_whole: false })
    )
    const request = {
      id: exchange,
      side: "request",
      decoded: false,
      pattern: "a",
      is_regex: false,
      match_case: false,
      limit: 1_000_000,
    } as const
    expect((await source.find(request, signal)).more).toBe(true)
    expect(call.mock.calls[0]?.[0].input).toMatchObject({ limit: 10_000 })
  })
})

describe("headers", () => {
  it("splits a large table and joins it in the right order", async () => {
    const id = (number: number) =>
      `exc_${number.toString(16).padStart(32, "0")}` as const
    const ids = Array.from({ length: 1001 }, (_, number) => id(number))
    const columns = Array.from({ length: 9 }, (_, number) => ({
      side: "request" as const,
      name: `x-${number}`,
    }))
    const { source, call } = connect(({ input }) => {
      const { exchanges, columns } = input as {
        exchanges: string[]
        columns: { name: string }[]
      }
      expect(exchanges.length).toBeLessThanOrEqual(500)
      expect(columns.length).toBeLessThanOrEqual(8)
      return reply({
        values: untrusted(
          exchanges.map((id) => columns.map(({ name }) => `${id} ${name}`))
        ),
      })
    })
    const values = await source.headers(ids, columns, signal)
    expect(call).toHaveBeenCalledTimes(6)
    expect(values).toEqual(
      ids.map((id) => columns.map(({ name }) => `${id} ${name}`))
    )
  })
})

describe("changes", () => {
  it("returns the action that undoes a change", async () => {
    const { source, call } = connect(({ command }) =>
      reply(
        command === "traffic.annotate"
          ? { changed: [exchange] }
          : { command: "traffic.annotate", items: [] }
      )
    )
    const input = { exchanges: [exchange], add_tags: ["a"] }
    const change = await source.annotate(input)
    expect(change).toEqual({ changed: [exchange], action })
    await source.undo(change.action)
    expect(call.mock.calls[1]?.[0]).toMatchObject({
      command: "history.undo",
      input: { action },
      project,
    })
  })
})

describe("watch", () => {
  it("hears whatever may have changed the traffic, and nothing else", async () => {
    const { source, tell, listeners } = connect(() => null)
    const hear = vi.fn()
    const stop = source.watch(hear)
    await vi.waitFor(() => expect(listeners.size).toBe(1))
    for (const [notice, times] of [
      [{ event: { kind: "changed", topic: "jobs" } }, 0],
      [{ state: { state: "connecting" } }, 0],
      [{ event: { kind: "changed", topic: "traffic" } }, 1],
      [{ state: { state: "ready" } }, 2],
      [{ event: { kind: "missed", count: 3 } }, 3],
      ["unreadable", 4],
    ] as const) {
      tell(notice)
      expect(hear).toHaveBeenCalledTimes(times)
    }
    stop()
    await vi.waitFor(() => expect(listeners.size).toBe(0))
    tell({ state: { state: "ready" } })
    expect(hear).toHaveBeenCalledTimes(4)
  })

  it("can end before it has begun", async () => {
    const { source, tell, listeners } = connect(() => null)
    const hear = vi.fn()
    source.watch(hear)()
    tell({ state: { state: "ready" } })
    await vi.waitFor(() => expect(listeners.size).toBe(0))
    expect(hear).not.toHaveBeenCalled()
  })
})
