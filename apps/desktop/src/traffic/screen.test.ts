import { describe, expect, it, vi } from "vitest"

import { ScreenActions } from "@/actions/screen-actions"
import { firstDifference } from "@/comparison/bytes"

import { annotateAll, ChangeHistory } from "./change-history"
import { writeBytes } from "./copy/write-bytes"
import {
  columnOfSort,
  DEFAULT_COLUMNS,
  headerColumn,
  isHeaderName,
  sortFieldOf,
  tableColumns,
} from "./columns"
import { compareExchanges, headerDifferences } from "./compare"
import { namesIn } from "./dialogs/marks-dialog"
import { findText } from "./find"
import { bytesOf } from "./format/bytes"
import { readHead } from "./format/head"
import { runInSlices } from "./format/slices"
import { formatDuration, formatSize } from "./formats"
import { bodyKind } from "./inspector/body-kind"
import { phasesOf } from "./inspector/details-view"
import {
  loadPart,
  memoryDocument,
  type MessageDocument,
  PART_BYTES,
  readBytes,
  storedDocument,
} from "./message-document"
import {
  MAX_SELECTED,
  NO_SELECTION,
  selectOnly,
  selectRange,
  toggleRow,
} from "./selection"
import type { ExchangeId, TrafficSource } from "./source"
import { rowWith } from "./test/rows"

const { signal } = new AbortController()
const rowOf = (number: number) => rowWith({}, { id: `exc_${number}` })

const sourceWith = (methods: Partial<TrafficSource>) =>
  methods as unknown as TrafficSource

describe("selection", () => {
  it("adds, removes and keeps single rows", () => {
    const one = selectOnly(rowOf(1))
    const two = toggleRow(one, rowOf(2))
    expect([...two.rows.keys()]).toEqual(["exc_1", "exc_2"])
    expect([...toggleRow(two, rowOf(1)).rows.keys()]).toEqual(["exc_2"])
    expect(one.rows.size).toBe(1)
  })

  it("grows and shrinks a range from the same start", () => {
    const start = selectOnly(rowOf(5))
    const long = selectRange(start, [5, 6, 7].map(rowOf), "exc_7")
    const short = selectRange(long, [5, 6].map(rowOf), "exc_6")
    expect(short.anchor).toBe("exc_5")
    expect(short.active).toBe("exc_6")
    expect(short.rows.size).toBe(2)
  })

  it("has a limit", () => {
    const rows = Array.from({ length: MAX_SELECTED + 5 }, (_, n) => rowOf(n))
    const all = selectRange(NO_SELECTION, rows, "exc_0")
    expect(all.rows.size).toBe(MAX_SELECTED)
    expect(toggleRow(all, rowOf(99_999)).rows.size).toBe(MAX_SELECTED)
  })
})

describe("columns", () => {
  it("connects every sortable column with its field", () => {
    for (const { id, isSortable } of tableColumns(DEFAULT_COLUMNS)) {
      const field = sortFieldOf(id)
      expect(field !== null).toBe(isSortable)
      if (field) expect(columnOfSort(field)).toBe(id)
    }
  })

  it("accepts only real header names", () => {
    for (const name of ["Server", "x-id", "a_b"]) {
      expect(isHeaderName(name)).toBe(true)
    }
    for (const name of ["", "a b", "a:b", "a\nb", "\u0430", "x".repeat(101)]) {
      expect(isHeaderName(name)).toBe(false)
    }
    expect(headerColumn({ side: "response", name: "ETag" }).id).toBe(
      headerColumn({ side: "response", name: "etag" }).id
    )
  })
})

describe("messages in parts", () => {
  it("reads what the engine sends, as text and as base64", () => {
    expect(readBytes({ encoding: "text", text: "a\u00e9" })).toEqual(
      Uint8Array.of(0x61, 0xc3, 0xa9)
    )
    expect(readBytes({ encoding: "base64", text: "AP8=" })).toEqual(
      Uint8Array.of(0, 255)
    )
  })

  it("covers every byte once and never cuts a character", async () => {
    const head = bytesOf("HTTP/1.1 200 OK\r\n\r\n")
    const body = bytesOf("\u20ac".repeat(PART_BYTES))
    const document = memoryDocument(head, body)
    const total = head.length + body.length
    let at = 0
    for (let index = 0; at < total; index += 1) {
      const part = await loadPart(document, index, "utf-8", signal)
      expect(part.start).toBe(at)
      at += part.message.bytes.length
      expect(part.hasMore).toBe(at < total)
      const text = new TextDecoder("utf-8", { fatal: true })
      expect(() => text.decode(part.message.bytes)).not.toThrow()
    }
    expect(at).toBe(total)
  })

  it("stops when a source promises more without giving any", async () => {
    const read = vi.fn<TrafficSource["read"]>().mockResolvedValue({
      content: { untrusted_content: { encoding: "text", text: "" } },
      damaged: false,
      length: 0,
      more: true,
      offset: 0,
    })
    const message = {
      body_size: 10,
      completeness: "complete" as const,
      head: { untrusted_content: { encoding: "text" as const, text: "" } },
      wire_size: 10,
    }
    const document: MessageDocument = storedDocument(
      sourceWith({ read }),
      "exc_1",
      "response",
      message,
      false
    )
    const { bytes, hasMore } = await document.readBody(0, 100, signal)
    expect([bytes.length, hasMore]).toEqual([0, false])
    expect(read).toHaveBeenCalledTimes(1)
  })
})

describe("find", () => {
  const find = (text: string, pattern: string, matchCase = false, limit = 10) =>
    runInSlices(
      findText(bytesOf(text), bytesOf(pattern), matchCase, limit),
      signal
    )

  it("counts bytes, ignores the case of letters and says when there is more", async () => {
    expect(await find("\u00e9Abc abc", "ABC")).toEqual({
      matches: [
        { offset: 2, length: 3 },
        { offset: 6, length: 3 },
      ],
      more: false,
    })
    expect((await find("Abc abc", "abc", true)).matches).toHaveLength(1)
    expect(await find("aaaa", "a", true, 2)).toMatchObject({ more: true })
    expect(await find("abc", "")).toMatchObject({ matches: [] })
  })

  it("can be stopped while it works on a hard case", async () => {
    const stop = new AbortController()
    const search = runInSlices(
      findText(
        bytesOf("a".repeat(4_000_000)),
        bytesOf(`${"a".repeat(900)}b`),
        true,
        10
      ),
      stop.signal
    )
    stop.abort(new Error("stopped"))
    await expect(search).rejects.toThrow("stopped")
  })

  it("gives other tasks a turn while it works", async () => {
    let hadTurn = false
    setTimeout(() => {
      hadTurn = true
    }, 0)
    function* untilOthersRan() {
      const end = performance.now() + 1_000
      while (!hadTurn && performance.now() < end) yield
      return hadTurn
    }
    expect(await runInSlices(untilOthersRan(), signal)).toBe(true)
  })
})

describe("compare", () => {
  it("finds the first different byte", () => {
    expect(firstDifference(bytesOf("abc"), bytesOf("abd"))).toBe(2)
    expect(firstDifference(bytesOf("ab"), bytesOf("abc"))).toBe(2)
    expect(firstDifference(bytesOf("ab"), bytesOf("ab"))).toBeNull()
  })

  it("joins repeated headers and ignores the case of names", () => {
    const headers = (text: string) => readHead(bytesOf(`x\r\n${text}`)).headers
    expect(
      headerDifferences(
        "response",
        headers("A: 1\r\nB: 1\r\nB: 2\r\n"),
        headers("a: 1\r\nB: 1\r\nC: 3\r\n")
      )
    ).toEqual([
      { part: "header", side: "response", name: "b", values: ["1, 2", "1"] },
      { part: "header", side: "response", name: "c", values: [null, "3"] },
    ])
  })

  it("does not call two missing messages different", async () => {
    const get = vi.fn().mockResolvedValue({ request: null, response: null })
    expect(
      await compareExchanges(sourceWith({ get }), rowOf(1), rowOf(2), signal)
    ).toEqual({ differences: [], isPartial: false })
  })
})

describe("changes", () => {
  const ids = Array.from(
    { length: 1_200 },
    (_, number): ExchangeId => `exc_${number}`
  )

  it("sends groups that the source accepts and reports where it failed", async () => {
    let calls = 0
    const annotate = vi.fn<TrafficSource["annotate"]>((input) => {
      calls += 1
      return calls === 3
        ? Promise.reject(new Error("disk full"))
        : Promise.resolve({ action: `act_${calls}`, changed: input.exchanges })
    })
    const outcome = await annotateAll(sourceWith({ annotate }), ids, {
      color: "red",
    })
    expect(
      annotate.mock.calls.map(([input]) => input.exchanges.length)
    ).toEqual([500, 500, 200])
    expect(outcome).toEqual({
      actions: ["act_1", "act_2"],
      done: 1_000,
      problem: "disk full",
    })
  })

  it("undoes all parts in reverse and does them again in order", async () => {
    const seen: string[] = []
    const history = new ChangeHistory({
      undo: (action) => {
        seen.push(`undo ${action}`)
        return Promise.resolve()
      },
      redo: (action) => {
        seen.push(`redo ${action}`)
        return Promise.resolve()
      },
    })
    history.report({ actions: ["act_1", "act_2"], done: 2, problem: null }, 2)
    await history.undo()
    await history.undo()
    await history.redo()
    expect(seen).toEqual([
      "undo act_2",
      "undo act_1",
      "redo act_1",
      "redo act_2",
    ])
    expect(history.getState().done).toHaveLength(1)
    await history.undo()
    history.report({ actions: ["act_3"], done: 1, problem: null }, 1)
    expect(history.getState().undone).toEqual([])
  })
})

describe("actions of a screen", () => {
  it("prefers an offer that can run, and forgets withdrawn ones", () => {
    const actions = new ScreenActions()
    const run = vi.fn()
    actions.offer("pane", { "message.findNext": { run } })
    actions.offer("screen", { "message.findNext": { run, reason: "closed" } })
    expect(actions.find("message.findNext")?.reason).toBeUndefined()
    actions.withdraw("pane")
    expect(actions.find("message.findNext")?.reason).toBe("closed")
  })

  it("tells listeners only about changes that can be seen", () => {
    const actions = new ScreenActions()
    const hear = vi.fn()
    actions.subscribe(hear)
    const offer = (reason?: string) =>
      actions.offer("screen", { "traffic.tag": { run: vi.fn(), reason } })
    offer()
    offer()
    expect(hear).toHaveBeenCalledTimes(1)
    offer("nothing selected")
    expect(hear).toHaveBeenCalledTimes(2)
  })
})

describe("small helpers", () => {
  it("writes sizes and durations", () => {
    expect([0, 999, 1_000, 999_960, 104_857_600].map(formatSize)).toEqual([
      "0 B",
      "999 B",
      "1.0 KB",
      "1.0 MB",
      "104.9 MB",
    ])
    expect([0.4, 148, 2_345].map(formatDuration)).toEqual([
      "0 ms",
      "148 ms",
      "2.35 s",
    ])
  })

  it("splits tags", () => {
    expect(namesIn(" a, b ,,a, c d ")).toEqual(["a", "b", "c d"])
  })

  it("never copies bytes as text that would change them", () => {
    expect(writeBytes(Uint8Array.of(0x61, 0xff), "text")).toBeNull()
    expect(writeBytes(Uint8Array.of(0x61, 0xff), "hex")).toBe("61 ff")
    expect(writeBytes(Uint8Array.of(0x61, 0xff), "base64")).toBe("Yf8=")
  })

  it("chooses the format by type, and by content only without a useful type", () => {
    const kinds = [
      ["application/json; charset=utf-8", ""],
      ["application/problem+json", ""],
      ["text/html", "{"],
      ["image/svg+xml", ""],
      ["application/x-www-form-urlencoded", ""],
      ["text/plain", " [1]"],
      [null, "{}"],
      ["image/png", "{"],
    ] as const
    expect(
      kinds.map(([type, start]) => bodyKind(type, bytesOf(start)))
    ).toEqual(["json", "json", "html", "xml", "form", "json", "json", "plain"])
  })

  it("never gives a step of the timing a negative length", () => {
    const phases = phasesOf({
      reused: null,
      connected: null,
      secured: 30,
      first_sent: 31,
      last_sent: 20,
      first_received: 90,
      finished: null,
    })
    expect(phases.map(({ start, end }) => [start, end])).toEqual([
      [0, 30],
      [30, 30],
      [30, 90],
    ])
  })
})
