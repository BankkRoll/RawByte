/**
 * Compares two JSON values or two forms by their names and values.
 *
 * Spacing and the order of names do not count. Numbers are compared as they are written, because
 * turning a long identifier into a number would change it.
 */
import { textOf } from "@/traffic/format/bytes"
import { decodeField, formFields } from "@/traffic/format/form"
import { JsonScanner } from "@/traffic/format/json-scanner"

/** The formats that can be compared by structure. */
export type StructureKind = "json" | "form"

/** Why a value has no structure that can be compared. */
export type StructureProblem = "broken" | "large"

/** One difference. Names and values come from a target. */
export type StructureDifference = {
  /** Place in the value, such as `/user/roles/0`. */
  path: string
  values: [string | null, string | null]
}

/** What differs, or why it cannot be said. */
export type StructureComparison =
  | { differences: StructureDifference[]; hasMore: boolean }
  | { side: 0 | 1; problem: StructureProblem }

const MAX_ENTRIES = 100_000
const MAX_DEPTH = 100
const MAX_DIFFERENCES = 2_000
const ENTRIES_PER_STEP = 500
/** Longest value that is shown, in bytes. */
const SHOWN = 400

type Entry = {
  kind: "object" | "array" | "string" | "other"
  bytes: Uint8Array
}
type Entries = Map<string, Entry>

/** Recognizes a format by its first characters. */
export function structureKind(bytes: Uint8Array): StructureKind | null {
  const start = textOf(bytes.subarray(0, 1_024)).trimStart()
  if (/^[[{]/.test(start)) return "json"
  return /^[^\s=&{}[\]"<>]+=[^\s]*\s*$/.test(start) ? "form" : null
}

const escapeName = (name: string) =>
  name.replaceAll("~", "~0").replaceAll("/", "~1")

/** Adds an entry under a path of its own, so that a repeated name is not lost. */
function addEntry(entries: Entries, path: string, entry: Entry): string {
  let own = path
  for (let copy = 2; entries.has(own); copy += 1) own = `${path}#${copy}`
  entries.set(own, entry)
  return own
}

/** Reads a string token. Two spellings of the same text give the same result. */
function stringOf(token: Uint8Array): string | null {
  try {
    const value: unknown = JSON.parse(textOf(token))
    return typeof value === "string" ? value : null
  } catch {
    return null
  }
}

type Open = {
  path: string
  isObject: boolean
  count: number
  /** Copies of each repeated name, so that looking for a free path stays fast. */
  names: Map<string, number>
}

function* readJson(
  bytes: Uint8Array
): Generator<undefined, Entries | StructureProblem> {
  const entries: Entries = new Map()
  const scanner = new JsonScanner(bytes)
  const open: Open[] = []
  let expected: "value" | "name" | "colon" | "next" = "value"
  let mayClose = false
  let name: string | null = null
  for (let count = 1; ; count += 1) {
    if (count % ENTRIES_PER_STEP === 0) yield
    if (entries.size > MAX_ENTRIES || open.length > MAX_DEPTH) return "large"
    const token = scanner.next()
    const place = bytes.subarray(scanner.start, scanner.end)
    const parent = open.at(-1)
    if (token === "end") {
      return parent === undefined && expected === "next" ? entries : "broken"
    }
    if (token === "broken") return "broken"
    if (token === "close") {
      const isObject = place[0] === 0x7d
      if (parent?.isObject !== isObject) return "broken"
      if (expected !== "next" && !mayClose) return "broken"
      open.pop()
      expected = "next"
      mayClose = false
      continue
    }
    if (expected === "next") {
      if (token !== "comma" || !parent) return "broken"
      expected = parent.isObject ? "name" : "value"
      continue
    }
    if (expected === "colon") {
      if (token !== "colon") return "broken"
      expected = "value"
      continue
    }
    mayClose = false
    if (expected === "name") {
      if (token !== "string") return "broken"
      name = stringOf(place)
      if (name === null) return "broken"
      expected = "colon"
      continue
    }
    if (token === "comma" || token === "colon") return "broken"

    let path = ""
    if (parent) {
      const part = parent.isObject
        ? escapeName(name ?? "")
        : String(parent.count)
      const copies = (parent.names.get(part) ?? 0) + 1
      if (parent.isObject) parent.names.set(part, copies)
      parent.count += 1
      path = `${parent.path}/${part}${copies > 1 ? `#${copies}` : ""}`
    }
    if (token === "open") {
      const isObject = place[0] === 0x7b
      const own = addEntry(entries, path, {
        kind: isObject ? "object" : "array",
        bytes: place,
      })
      open.push({ path: own, isObject, count: 0, names: new Map() })
      expected = isObject ? "name" : "value"
      mayClose = true
      continue
    }
    if (token === "string" && stringOf(place) === null) return "broken"
    addEntry(entries, path, {
      kind: token === "string" ? "string" : "other",
      bytes: place,
    })
    expected = "next"
  }
}

function* readForm(
  bytes: Uint8Array
): Generator<undefined, Entries | StructureProblem> {
  const entries: Entries = new Map()
  const names = new Map<string, number>()
  for (const field of formFields(bytes)) {
    if (entries.size % ENTRIES_PER_STEP === 0) yield
    if (entries.size >= MAX_ENTRIES) return "large"
    const name = escapeName(textOf(decodeField(field.name)))
    const copies = (names.get(name) ?? 0) + 1
    names.set(name, copies)
    addEntry(entries, `/${name}${copies > 1 ? `#${copies}` : ""}`, {
      kind: "other",
      bytes: decodeField(field.value),
    })
  }
  return entries
}

const isSameBytes = (left: Uint8Array, right: Uint8Array) =>
  left.length === right.length &&
  left.every((byte, index) => byte === right[index])

function isSame(left: Entry, right: Entry): boolean {
  if (left.kind !== right.kind) return false
  if (left.kind === "object" || left.kind === "array") return true
  return (
    isSameBytes(left.bytes, right.bytes) ||
    (left.kind === "string" && stringOf(left.bytes) === stringOf(right.bytes))
  )
}

function shownValue(entry: Entry | undefined): string | null {
  if (!entry) return null
  if (entry.kind === "object") return "{}"
  if (entry.kind === "array") return "[]"
  const text = textOf(entry.bytes.subarray(0, SHOWN))
  return entry.bytes.length > SHOWN ? `${text}\u2026` : text
}

/** Compares two values of the same kind. */
export function* compareStructure(
  kind: StructureKind,
  first: Uint8Array,
  second: Uint8Array
): Generator<undefined, StructureComparison> {
  const read = kind === "json" ? readJson : readForm
  const left = yield* read(first)
  if (typeof left === "string") return { side: 0, problem: left }
  const right = yield* read(second)
  if (typeof right === "string") return { side: 1, problem: right }

  const differences: StructureDifference[] = []
  let count = 0
  for (const path of new Set([...left.keys(), ...right.keys()])) {
    count += 1
    if (count % ENTRIES_PER_STEP === 0) yield
    const [a, b] = [left.get(path), right.get(path)]
    if (a && b && isSame(a, b)) continue
    if (differences.length >= MAX_DIFFERENCES) {
      return { differences, hasMore: true }
    }
    differences.push({ path, values: [shownValue(a), shownValue(b)] })
  }
  return { differences, hasMore: false }
}
