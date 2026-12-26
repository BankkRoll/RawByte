/** Finds what differs between two versions, apart from the text of their bodies. */
import {
  compareExchanges,
  type Difference as ExchangeDifference,
} from "@/traffic/compare"
import type {
  ExchangeId,
  MessageSide,
  TrafficRow,
  TrafficSource,
} from "@/traffic/source"

import { answerOf } from "./names"
import type { Version } from "./source"

/** One part that differs. Values come from a target. */
export type VersionDifference = {
  /** Names the part in the list of ignored fields. */
  key: string
  kind:
    | "status"
    | "method"
    | "host"
    | "path"
    | "duration"
    | "size"
    | "requestHeader"
    | "responseHeader"
    | "requestBody"
    | "responseBody"
  /** Name of the header. */
  name: string
  values: [string | number | null, string | number | null]
  /** The first byte of a body that differs. */
  offset: number | null
}

/** Prefix of the keys that name a place in a JSON body or form. */
export const PLACE_PREFIX = "json:"

/** Reads a row, for the functions that work on rows. */
export async function rowOf(
  source: TrafficSource,
  id: ExchangeId,
  signal: AbortSignal
): Promise<TrafficRow> {
  const { row } = await source.get(id, signal)
  return {
    ...row,
    context: { number: null, source: null, identity: null, in_scope: null },
  }
}

const upper = (side: MessageSide, part: "Header" | "Body") =>
  `${side}${part}` as const

function named(difference: ExchangeDifference): VersionDifference {
  const { part } = difference
  if (part === "header") {
    const { side, name, values } = difference
    const key = `header:${name.toLowerCase()}`
    return { key, kind: upper(side, "Header"), name, values, offset: null }
  }
  if (part === "body") {
    const { side, sizes, offset } = difference
    return {
      key: `body:${side}`,
      kind: upper(side, "Body"),
      name: "",
      values: sizes,
      offset,
    }
  }
  return {
    key: part,
    kind: part,
    name: "",
    values: difference.values,
    offset: null,
  }
}

/** Compares status, time, size, address and headers, and says whether the bodies are equal. */
export async function compareVersions(
  source: TrafficSource,
  first: Version,
  second: Version,
  signal: AbortSignal
): Promise<{ differences: VersionDifference[]; isPartial: boolean }> {
  const [left, right] = [answerOf(first), answerOf(second)]
  if (!left?.exchange || !right?.exchange) {
    throw new Error("One of these versions has no stored request.")
  }
  const [one, two] = await Promise.all([
    rowOf(source, left.exchange, signal),
    rowOf(source, right.exchange, signal),
  ])
  const compared = await compareExchanges(source, one, two, signal)
  const numbers = [
    { kind: "duration", values: [left.duration_ms, right.duration_ms] },
    { kind: "size", values: [left.size, right.size] },
  ] as const
  const all = [
    ...compared.differences.map(named),
    ...numbers
      .filter(({ values }) => values[0] !== values[1])
      .map(({ kind, values }): VersionDifference => ({
        key: kind,
        kind,
        name: "",
        values: [...values],
        offset: null,
      })),
  ]
  // The status is what people look at first.
  const order = ["status", "duration", "size"]
  const rank = ({ kind }: VersionDifference) => {
    const place = order.indexOf(kind)
    return place < 0 ? order.length : place
  }
  return {
    differences: all.sort((a, b) => rank(a) - rank(b)),
    isPartial: compared.isPartial,
  }
}
