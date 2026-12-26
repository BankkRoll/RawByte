import { describe, expect, it } from "vitest"

import { bytesOf, textOf } from "@/traffic/format/bytes"
import { randomFrom } from "@/traffic/test/random"

import {
  convertRequest,
  countLineEnds,
  editRequest,
  MAX_FIELDS,
  readRequest,
  type RequestEdit,
} from "./request"

const REQUEST = bytesOf(
  "POST /a?b=1 HTTP/1.1\r\nHost: shop.test\r\nx-odd:no space\r\nX-Twice: 1\r\nX-Twice: 2\r\n\r\nbody\0\r\n"
)

const problemOf = (text: string | Uint8Array, protocol?: "http2") => {
  const bytes = typeof text === "string" ? bytesOf(text) : text
  const reading = readRequest(bytes, protocol ?? "http1", true)
  return "problem" in reading ? `${reading.problem} ${reading.line}` : null
}

function edited(edit: RequestEdit, bytes = REQUEST): string | null {
  const next = editRequest(bytes, "http1", true, edit)
  return next && textOf(next)
}

describe("reading", () => {
  it("finds the parts and leaves order, case and repeats alone", () => {
    const reading = readRequest(REQUEST, "http1", true)
    if ("problem" in reading) throw new Error(reading.problem)
    const { method, path, fields, bodyStart } = reading.request
    expect([method, path]).toEqual(["POST", "/a?b=1"])
    expect(fields.map(({ name, value }) => [name, value])).toEqual([
      ["Host", "shop.test"],
      ["x-odd", "no space"],
      ["X-Twice", "1"],
      ["X-Twice", "2"],
    ])
    expect(textOf(REQUEST.subarray(bodyStart))).toBe("body\0\r\n")
  })

  it("names the first line that cannot be shown exactly", () => {
    expect(problemOf("")).toBe("noEnd 1")
    expect(problemOf("GET / HTTP/1.1\r\nHost: a")).toBe("noEnd 1")
    expect(problemOf("GET  / HTTP/1.1\r\n\r\n")).toBe("start 1")
    expect(problemOf("GET /\r\n\r\n")).toBe("start 1")
    expect(problemOf("GET / HTTP/1.1\r\nnothing\r\n\r\n")).toBe("field 2")
    expect(problemOf("GET / HTTP/1.1\r\nA : 1\r\n\r\n")).toBe("field 2")
    expect(problemOf("GET / HTTP/1.1\r\nA: 1\r\n b\r\n\r\n")).toBe("folded 3")
    expect(problemOf("GET / HTTP/1.1\r\nA: 1\r2\r\n\r\n")).toBe("control 2")
    expect(problemOf("GET / HTTP/1.1\r\nA: 1\0\r\n\r\n")).toBe("control 2")
    expect(problemOf("GET /\0 HTTP/1.1\r\n\r\n")).toBe("control 1")
    const broken = bytesOf("GET / HTTP/1.1\r\nA: ?\r\n\r\n")
    broken[19] = 0xff
    expect(problemOf(broken)).toBe("encoding 2")
    const many = "A: 1\r\n".repeat(MAX_FIELDS + 1)
    expect(problemOf(`GET / HTTP/1.1\r\n${many}\r\n`)).toBe("large 1")
    expect(problemOf("accept: a\r\n\r\n", "http2")).toBe("start 1")
    expect(
      problemOf(":method: A\r\n:method: B\r\n:path: /\r\n\r\n", "http2")
    ).toBe("start 1")
  })

  it("takes spaces inside a variable, unless variables are off", () => {
    const bytes = bytesOf("GET /{{ a | url }} HTTP/1.1\r\n\r\n")
    const reading = readRequest(bytes, "http1", true)
    expect("request" in reading && reading.request.path).toBe("/{{ a | url }}")
    expect(readRequest(bytes, "http1", false)).toEqual({
      problem: "start",
      line: 1,
    })
  })
})

describe("editing", () => {
  it("changes only the edited part", () => {
    const text = textOf(REQUEST)
    expect(edited({ part: "method", text: "PUT" })).toBe(
      text.replace("POST", "PUT")
    )
    expect(edited({ part: "path", text: "/é" })).toBe(
      text.replace("/a?b=1", "/é")
    )
    expect(edited({ part: "value", index: 1, text: "x" })).toBe(
      text.replace("no space", "x")
    )
    expect(edited({ part: "value", index: 1, text: " x" })).toBe(
      text.replace("no space", "  x")
    )
    expect(edited({ part: "remove", index: 2 })).toBe(
      text.replace("X-Twice: 1\r\n", "")
    )
    expect(edited({ part: "add", name: "A", value: "1" })).toBe(
      text.replace("X-Twice: 2\r\n", "X-Twice: 2\r\nA: 1\r\n")
    )
    expect(edited({ part: "body", bytes: Uint8Array.of(0, 13) })).toBe(
      text.replace("body\0\r\n", "\0\r")
    )
  })

  it("refuses text that would change another part", () => {
    for (const edit of [
      { part: "value", index: 0, text: "a\r\nX-Evil: 1" },
      { part: "name", index: 0, text: "A: 1\r\nB" },
      { part: "name", index: 0, text: "A:B" },
      { part: "method", text: "GET /x" },
      { part: "method", text: "" },
      { part: "path", text: "/a HTTP/1.1\r\nX: 1\r\n\r\n" },
      { part: "value", index: 9, text: "a" },
    ] as const) {
      expect(edited(edit), JSON.stringify(edit)).toBeNull()
    }
  })

  it("keeps every other byte through 3,000 random edits", () => {
    const { random, pick } = tools(7)
    let bytes = REQUEST
    let accepted = 0
    for (let turn = 0; turn < 3_000; turn += 1) {
      const reading = readRequest(bytes, "http1", true)
      if ("problem" in reading) throw new Error(reading.problem)
      const { fields, bodyStart } = reading.request
      const index = random(fields.length + 1)
      const text = pick([
        "a",
        "",
        " b",
        "é",
        "{{x y}}",
        "a:b",
        "\r\n",
        "\n",
        "\0",
        "c d",
      ])
      const part = pick([
        "name",
        "value",
        "method",
        "path",
        "add",
        "remove",
      ] as const)
      const edit: RequestEdit =
        part === "add"
          ? { part, name: "N", value: text }
          : part === "remove"
            ? { part, index }
            : part === "method" || part === "path"
              ? { part, text }
              : { part, index, text }
      const next = editRequest(bytes, "http1", true, edit)
      if (!next) continue
      accepted += 1
      const after = readRequest(next, "http1", true)
      if ("problem" in after) throw new Error(after.problem)
      const grown = { add: 1, remove: -1 }[part as string] ?? 0
      expect(after.request.fields.length).toBe(fields.length + grown)
      expect(next.subarray(after.request.bodyStart)).toEqual(
        bytes.subarray(bodyStart)
      )
      if (after.request.fields.length < 40) bytes = next
    }
    expect(accepted).toBeGreaterThan(800)
  })
})

describe("another protocol", () => {
  it("rewrites the request and comes back with the same meaning", () => {
    const place = { scheme: "https", host: "api.test" }
    const there = convertRequest(REQUEST, "http2", true, place)
    if ("problem" in there) throw new Error(there.problem)
    expect(textOf(there.bytes)).toBe(
      ":method: POST\r\n:scheme: https\r\n:authority: shop.test\r\n:path: /a?b=1\r\nx-odd: no space\r\nx-twice: 1\r\nx-twice: 2\r\n\r\nbody\0\r\n"
    )
    const back = convertRequest(there.bytes, "http1", true, place)
    if ("problem" in back) throw new Error(back.problem)
    expect(textOf(back.bytes)).toMatch(
      /^POST \/a\?b=1 HTTP\/1\.1\r\nHost: shop\.test\r\n/
    )
  })

  it("refuses what it would have to guess", () => {
    const place = { scheme: "https", host: "api.test" }
    expect(convertRequest(bytesOf("x"), "http2", true, place)).toEqual({
      problem: "unreadable",
    })
    const chunked =
      "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
    expect(convertRequest(bytesOf(chunked), "http2", true, place)).toEqual({
      problem: "chunked",
    })
  })
})

it("counts every kind of line end of the head", () => {
  expect(countLineEnds(bytesOf("a\r\nb\nc\rd\r\n\r\n\n\n\r"))).toEqual({
    crlf: 3,
    lf: 1,
    cr: 1,
  })
})

function tools(seed: number) {
  const random = randomFrom(seed)
  const pick = <Value>(values: readonly Value[]): Value => {
    const value = values[random(values.length)]
    if (value === undefined) throw new Error("nothing to pick from")
    return value
  }
  return { random, pick }
}
