/**
 * Reads a request into its parts and changes one part without touching any other byte.
 *
 * The bytes are the only truth. What cannot be shown in fields exactly is refused with a reason, so
 * the person goes on with the raw bytes instead of seeing a repaired version of them.
 */
import { bytesOf, exactTextOf, joinBytes } from "@/traffic/format/bytes"

import type { Protocol } from "./source"

/** A part of the bytes. */
export type Range = { start: number; end: number }

/** One field line, with the places of its parts. */
export type RequestField = {
  name: string
  value: string
  nameRange: Range
  valueRange: Range
  /** The whole line with its end. */
  line: Range
  /** Whether a space stands between the colon and the value. */
  hasSpace: boolean
}

/** A request that can be shown in fields. */
export type ParsedRequest = {
  method: string
  path: string
  methodRange: Range
  pathRange: Range
  fields: readonly RequestField[]
  /** The line end that a new line gets. */
  lineEnd: "\r\n" | "\n"
  /** Place of the empty line. New fields go in front of it. */
  headEnd: number
  bodyStart: number
}

/** Why bytes cannot be shown in fields. */
export type RequestProblem =
  "start" | "noEnd" | "field" | "folded" | "control" | "encoding" | "large"

/** The parts, or the first line that prevents them. */
export type RequestReading =
  { request: ParsedRequest } | { problem: RequestProblem; line: number }

/** Largest head that is shown in fields, in bytes. */
export const MAX_HEAD_BYTES = 262_144

/** Most lines that are shown as fields. */
export const MAX_FIELDS = 500

const LF = 0x0a
const CR = 0x0d
const SPACE = 0x20
const COLON = 0x3a
// Tab is allowed in values, and everything else below a space is not.
// eslint-disable-next-line no-control-regex -- the check is about these characters
const CONTROL = /[\0-\x08\n-\x1f\x7f]/
const VARIABLE = /\{\{.*?\}\}/g

type Line = Range & { textEnd: number }

function linesOf(
  bytes: Uint8Array
): { lines: Line[]; bodyStart: number } | RequestProblem {
  const lines: Line[] = []
  let at = 0
  while (at < bytes.length) {
    const found = bytes.indexOf(LF, at)
    if (found < 0) return "noEnd"
    if (found > MAX_HEAD_BYTES || lines.length > MAX_FIELDS) return "large"
    const textEnd = found > at && bytes[found - 1] === CR ? found - 1 : found
    if (textEnd === at) return { lines, bodyStart: found + 1 }
    lines.push({ start: at, end: found + 1, textEnd })
    at = found + 1
  }
  return "noEnd"
}

/** Reads one field line. The first colon of an HTTP/2 name such as `:path` belongs to the name. */
function fieldAt(bytes: Uint8Array, line: Line): RequestField | RequestProblem {
  const first = bytes[line.start]
  if (first === SPACE || first === 0x09) return "folded"
  const colon = bytes.indexOf(COLON, line.start + 1)
  if (colon < 0 || colon >= line.textEnd) return "field"
  const hasSpace = bytes[colon + 1] === SPACE && colon + 1 < line.textEnd
  const nameRange = { start: line.start, end: colon }
  const valueRange = { start: colon + (hasSpace ? 2 : 1), end: line.textEnd }
  const name = exactTextOf(bytes.subarray(nameRange.start, nameRange.end))
  const value = exactTextOf(bytes.subarray(valueRange.start, valueRange.end))
  if (name === null || value === null) return "encoding"
  if (CONTROL.test(name) || CONTROL.test(value)) return "control"
  if (/\s/.test(name.replaceAll(VARIABLE, ""))) return "field"
  return { name, value, nameRange, valueRange, line, hasSpace }
}

/**
 * Reads a request.
 *
 * @param hasVariables Whether double braces are variables. A variable may contain spaces.
 */
export function readRequest(
  bytes: Uint8Array,
  protocol: Protocol,
  hasVariables: boolean
): RequestReading {
  const found = linesOf(bytes)
  if (typeof found === "string") return { problem: found, line: 1 }
  const { lines, bodyStart } = found
  const [first] = lines
  if (!first) return { problem: "start", line: 1 }

  const fields: RequestField[] = []
  for (const [index, line] of lines.entries()) {
    if (index === 0 && protocol === "http1") continue
    const field = fieldAt(bytes, line)
    if (typeof field === "string") return { problem: field, line: index + 1 }
    fields.push(field)
  }
  const common = {
    fields,
    lineEnd: first.end - first.textEnd === 2 ? "\r\n" : "\n",
    headEnd: lines.at(-1)?.end ?? 0,
    bodyStart,
  } as const

  if (protocol === "http2") {
    const pseudo = (name: string) =>
      fields.filter((field) => field.name === name)
    const [method, ...moreMethods] = pseudo(":method")
    const [path, ...morePaths] = pseudo(":path")
    if (!method || !path || moreMethods.length + morePaths.length > 0) {
      return { problem: "start", line: 1 }
    }
    return {
      request: {
        ...common,
        method: method.value,
        path: path.value,
        methodRange: method.valueRange,
        pathRange: path.valueRange,
      },
    }
  }

  const start = exactTextOf(bytes.subarray(first.start, first.textEnd))
  if (start === null) return { problem: "encoding", line: 1 }
  if (CONTROL.test(start)) return { problem: "control", line: 1 }
  // The spaces inside a variable do not separate the parts.
  const shape = hasVariables
    ? start.replaceAll(VARIABLE, (variable) => "x".repeat(variable.length))
    : start
  const match = /^(\S+) (\S+) HTTP\/\d\.\d$/.exec(shape)
  if (!match) return { problem: "start", line: 1 }
  const method = start.slice(0, match[1]?.length)
  const pathStart = method.length + 1
  const path = start.slice(pathStart, pathStart + (match[2]?.length ?? 0))
  const methodRange = { start: 0, end: bytesOf(method).length }
  return {
    request: {
      ...common,
      method,
      path,
      methodRange,
      pathRange: {
        start: methodRange.end + 1,
        end: methodRange.end + 1 + bytesOf(path).length,
      },
    },
  }
}

/** Puts other bytes in the place of a range. */
export function splice(
  bytes: Uint8Array,
  { start, end }: Range,
  added: Uint8Array | string
): Uint8Array {
  return joinBytes([
    bytes.subarray(0, start),
    typeof added === "string" ? bytesOf(added) : added,
    bytes.subarray(end),
  ])
}

/** One change of a part. */
export type RequestEdit =
  | { part: "method" | "path"; text: string }
  | { part: "name" | "value"; index: number; text: string }
  | { part: "add"; name: string; value: string }
  | { part: "remove"; index: number }
  | { part: "body"; bytes: Uint8Array }

function apply(
  bytes: Uint8Array,
  request: ParsedRequest,
  edit: RequestEdit
): Uint8Array | null {
  switch (edit.part) {
    case "method":
      return splice(bytes, request.methodRange, edit.text)
    case "path":
      return splice(bytes, request.pathRange, edit.text)
    case "add": {
      const line = `${edit.name}: ${edit.value}${request.lineEnd}`
      return splice(
        bytes,
        { start: request.headEnd, end: request.headEnd },
        line
      )
    }
    case "body":
      return splice(
        bytes,
        { start: request.bodyStart, end: bytes.length },
        edit.bytes
      )
    case "remove":
    case "name":
    case "value": {
      const field = request.fields[edit.index]
      return field ? applyToField(bytes, field, edit) : null
    }
  }
}

function applyToField(
  bytes: Uint8Array,
  field: RequestField,
  edit: Extract<RequestEdit, { index: number }>
): Uint8Array {
  switch (edit.part) {
    case "remove":
      return splice(bytes, field.line, "")
    case "name":
      return splice(bytes, field.nameRange, edit.text)
    case "value": {
      // Without this, a space at the start would read as the one behind the colon.
      const needsSpace = !field.hasSpace && edit.text.startsWith(" ")
      return splice(
        bytes,
        field.valueRange,
        needsSpace ? ` ${edit.text}` : edit.text
      )
    }
  }
}

/**
 * Changes one part of a request.
 *
 * @returns The new bytes, or null when they would not read back as exactly this change. A name with
 *   a line end in it, for example, would silently become two lines.
 */
export function editRequest(
  bytes: Uint8Array,
  protocol: Protocol,
  hasVariables: boolean,
  edit: RequestEdit
): Uint8Array | null {
  const before = readRequest(bytes, protocol, hasVariables)
  if ("problem" in before) return null
  const next = apply(bytes, before.request, edit)
  if (next === null) return null
  const after = readRequest(next, protocol, hasVariables)
  if ("problem" in after) return null
  return reads(before.request, after.request, edit) ? next : null
}

function reads(
  before: ParsedRequest,
  after: ParsedRequest,
  edit: RequestEdit
): boolean {
  const pairs = before.fields.map(({ name, value }) => [name, value])
  const expected = { method: before.method, path: before.path }
  switch (edit.part) {
    case "method":
    case "path": {
      expected[edit.part] = edit.text
      const at = before.fields.findIndex(({ name }) => name === `:${edit.part}`)
      if (at >= 0) pairs[at] = [`:${edit.part}`, edit.text]
      break
    }
    case "name":
    case "value": {
      const old = before.fields[edit.index]
      if (!old) return false
      pairs[edit.index] =
        edit.part === "name" ? [edit.text, old.value] : [old.name, edit.text]
      if (old.name === ":method") expected.method = after.method
      if (old.name === ":path") expected.path = after.path
      break
    }
    case "add":
      pairs.push([edit.name, edit.value])
      break
    case "remove":
      pairs.splice(edit.index, 1)
      break
    case "body":
      break
  }
  return (
    after.method === expected.method &&
    after.path === expected.path &&
    JSON.stringify(after.fields.map(({ name, value }) => [name, value])) ===
      JSON.stringify(pairs)
  )
}

/** Fields that belong to one connection and that HTTP/2 forbids. */
const CONNECTION_FIELDS = new Set([
  "connection",
  "keep-alive",
  "proxy-connection",
  "transfer-encoding",
  "upgrade",
  "host",
])

/** Why a request cannot be written for another protocol. */
export type ConversionProblem = "unreadable" | "chunked"

/**
 * Writes a request for another protocol.
 *
 * @param scheme The scheme that HTTP/2 names.
 * @param host The host to name when the request has none.
 */
export function convertRequest(
  bytes: Uint8Array,
  to: Protocol,
  hasVariables: boolean,
  { scheme, host }: { scheme: string; host: string }
): { bytes: Uint8Array } | { problem: ConversionProblem } {
  const from: Protocol = to === "http2" ? "http1" : "http2"
  const reading = readRequest(bytes, from, hasVariables)
  if ("problem" in reading) return { problem: "unreadable" }
  const { method, path, fields, bodyStart } = reading.request
  const valueOf = (wanted: string) =>
    fields.find(({ name }) => name.toLowerCase() === wanted)?.value
  if (to === "http2" && valueOf("transfer-encoding") !== undefined) {
    return { problem: "chunked" }
  }
  const lines =
    to === "http2"
      ? [
          `:method: ${method}`,
          `:scheme: ${scheme}`,
          `:authority: ${valueOf("host") ?? host}`,
          `:path: ${path}`,
          ...fields
            .filter(({ name }) => !CONNECTION_FIELDS.has(name.toLowerCase()))
            .map(({ name, value }) =>
              name.includes("{{")
                ? `${name}: ${value}`
                : `${name.toLowerCase()}: ${value}`
            ),
        ]
      : [
          `${method} ${path} HTTP/1.1`,
          `Host: ${valueOf(":authority") ?? host}`,
          ...fields
            .filter(({ name }) => !name.startsWith(":"))
            .map(({ name, value }) => `${name}: ${value}`),
        ]
  return {
    bytes: joinBytes([
      bytesOf(`${lines.join("\r\n")}\r\n\r\n`),
      bytes.subarray(bodyStart),
    ]),
  }
}

/** Counts how the lines of the head end. A lone CR can hide a line from some servers. */
export function countLineEnds(bytes: Uint8Array): {
  crlf: number
  lf: number
  cr: number
} {
  const counts = { crlf: 0, lf: 0, cr: 0 }
  const end = Math.min(bytes.length, MAX_HEAD_BYTES)
  let start = 0
  for (let at = 0; at < end; at += 1) {
    const byte = bytes[at]
    if (byte === CR && bytes[at + 1] !== LF) counts.cr += 1
    if (byte !== LF) continue
    const isPair = at > 0 && bytes[at - 1] === CR
    counts[isPair ? "crlf" : "lf"] += 1
    if (at - start === (isPair ? 1 : 0)) break
    start = at + 1
  }
  return counts
}
