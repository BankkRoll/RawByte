/** Finds what differs between two exchanges. */
import type { MessageOutput } from "@rawbyte/protocol"

import { type Header, readHead } from "./format/head.ts"
import { readBytes, storedDocument } from "./message-document.ts"
import type { SideInput, TrafficRow, TrafficSource } from "./source.ts"

/** Largest part of each body that is compared, in bytes. */
export const COMPARED_BYTES = 4_194_304

/** Two bodies that are not the same. */
type BodyDifference = {
  part: "body"
  side: SideInput
  sizes: [number, number]
  /** First byte that is not the same, or null when it is after the compared part. */
  offset: number | null
}

/** One difference. The values come from targets. */
export type Difference =
  | {
      part: "method" | "host" | "path" | "status"
      values: [string | null, string | null]
    }
  | {
      part: "header"
      side: SideInput
      name: string
      values: [string | null, string | null]
    }
  | BodyDifference

/** Everything that differs. */
export type Comparison = {
  differences: Difference[]
  /** Whether a body was longer than what was compared. */
  isPartial: boolean
}

function headerValues(headers: readonly Header[]): Map<string, string> {
  const values = new Map<string, string>()
  for (const { name, value } of headers) {
    const key = name.toLowerCase()
    const before = values.get(key)
    values.set(key, before === undefined ? value : `${before}, ${value}`)
  }
  return values
}

/** Lists headers that are missing on one side or have another value. */
export function headerDifferences(
  side: SideInput,
  first: readonly Header[],
  second: readonly Header[]
): Difference[] {
  const left = headerValues(first)
  const right = headerValues(second)
  return [...new Set([...left.keys(), ...right.keys()])]
    .filter((name) => left.get(name) !== right.get(name))
    .map((name) => ({
      part: "header",
      side,
      name,
      values: [left.get(name) ?? null, right.get(name) ?? null],
    }))
}

/** Returns the first place where two byte strings differ, or null when they are equal. */
export function firstDifference(
  first: Uint8Array,
  second: Uint8Array
): number | null {
  const shorter = Math.min(first.length, second.length)
  for (let index = 0; index < shorter; index += 1) {
    if (first[index] !== second[index]) return index
  }
  return first.length === second.length ? null : shorter
}

const fieldsOf = ({ traffic, status }: TrafficRow) => {
  const { method, host, path, query } = traffic.untrusted_content
  return {
    method,
    host,
    path: query === null ? path : `${path}?${query}`,
    status: status === null ? null : String(status),
  }
}

/** Compares two exchanges: address, status, headers and stored bodies. */
export async function compareExchanges(
  source: TrafficSource,
  first: TrafficRow,
  second: TrafficRow,
  signal: AbortSignal
): Promise<Comparison> {
  const [left, right] = [fieldsOf(first), fieldsOf(second)]
  const parts = ["method", "host", "path", "status"] as const
  const differences: Difference[] = parts
    .filter((part) => left[part] !== right[part])
    .map((part) => ({ part, values: [left[part], right[part]] }))
  let isPartial = false

  const [one, two] = await Promise.all([
    source.get(first.id, signal),
    source.get(second.id, signal),
  ])
  for (const side of ["request", "response"] as const) {
    const headersOf = (message: MessageOutput | null) =>
      message === null
        ? []
        : readHead(readBytes(message.head.untrusted_content)).headers
    differences.push(
      ...headerDifferences(side, headersOf(one[side]), headersOf(two[side]))
    )
    const bodyOf = async (row: TrafficRow, message: MessageOutput | null) => {
      if (message === null) return { bytes: new Uint8Array(), hasMore: false }
      const stored = storedDocument(source, row.id, side, message, false)
      return stored.readBody(0, COMPARED_BYTES, signal)
    }
    const [a, b] = await Promise.all([
      bodyOf(first, one[side]),
      bodyOf(second, two[side]),
    ])
    isPartial ||= a.hasMore || b.hasMore
    const sizes: [number, number] = [
      one[side]?.body_size ?? 0,
      two[side]?.body_size ?? 0,
    ]
    const offset = firstDifference(a.bytes, b.bytes)
    if (offset !== null || sizes[0] !== sizes[1]) {
      differences.push({ part: "body", side, sizes, offset })
    }
  }
  return { differences, isPartial }
}
