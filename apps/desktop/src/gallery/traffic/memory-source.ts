/**
 * A traffic source in memory, for the gallery and the browser suite only.
 *
 * It makes up to a million rows from their number, so it needs no storage. Its filter only compares
 * words: it is a stand-in for the engine and not a second implementation of the query language.
 */
import type {
  ProblemOutput,
  QueryCompleteOutput,
  TrafficGetOutput,
} from "@rawbyte/protocol"

import { bytesOf } from "@/traffic/format/bytes"
import { readHead, valuesOf } from "@/traffic/format/head"
import type {
  ExchangeDetails,
  ExchangeId,
  FindMatch,
  FindRequest,
  FindResult,
  RecordedActionId,
  SearchRequest,
  SortField,
  TrafficRow,
  TrafficSource,
  SideInput,
} from "@/traffic/source"

import {
  addressOf,
  bodyOf,
  type LabBody,
  type LabExchange,
  LAB_EXCHANGES,
  statusLine,
  USER_AGENT,
} from "./messages"

const START = Date.UTC(2026, 11, 25, 9)
const SCANNED_ROWS = 50_000
const PIECE = 262_144

const HOSTS = [
  "api.shop.test",
  "www.shop.test",
  "cdn.shop.test",
  "accounts.shop.test",
  "a-very-long-service-name.internal.shop.test",
]
const PATHS = [
  "/v1/orders/",
  "/v1/users/",
  "/static/chunk-",
  "/v2/search/",
  "/health/",
  "/graphql/",
]
const METHODS = ["GET", "GET", "GET", "POST", "PUT", "DELETE", "PATCH"]
const STATUSES = [200, 200, 200, 304, 201, 404, 401, 500, null]
const TYPES = ["application/json", "text/html; charset=utf-8", "image/png"]
const SOURCES = ["browser", "user", "agent"]
const FIELDS = [
  "host",
  "method",
  "path",
  "status",
  "type",
  "tag",
  "size",
  "duration",
]

/** Mixes the bits of a number, so that neighbors differ. */
function mix(number: number): number {
  const mixed = Math.imul(number ^ (number >>> 15), 0x2c1b3c6d)
  return (mixed ^ (mixed >>> 12)) >>> 0
}

const pick = <Value>(values: readonly Value[], number: number): Value => {
  const value = values[number % values.length]
  if (value === undefined) throw new Error("nothing to pick from")
  return value
}

type Marks = {
  color: string | null
  tags: string[]
  notes: string[]
  pins: { id: `evi_${string}`; note: string }[]
  changed: number
}

/** Messages of a WebSocket in one page. */
const STREAM_PAGE = 200

const NO_MARKS: Marks = {
  color: null,
  tags: [],
  notes: [],
  pins: [],
  changed: 0,
}

/** The source, with the controls that tests need. */
export type MemorySource = TrafficSource & {
  /** Adds new exchanges, as if traffic arrived. */
  arrive: (count: number) => void
}

const lettersOf = (word: string) => Array.from(word).sort().join("")

const idOf = (number: number): ExchangeId =>
  `exc_${number.toString(32).padStart(10, "0")}`
const numberOf = (id: ExchangeId) => parseInt(id.slice(4), 32)

/** Fails when the caller has stopped, and lets others run first. */
async function turn(signal?: AbortSignal): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0))
  signal?.throwIfAborted()
}

/** Writes bytes the way the engine sends them. */
export function encode(bytes: Uint8Array) {
  let binary = ""
  for (let at = 0; at < bytes.length; at += 32_768) {
    binary += String.fromCharCode(...bytes.subarray(at, at + 32_768))
  }
  return { encoding: "base64" as const, text: btoa(binary) }
}

/** Finds a pattern in a message, in pieces so that others can run in between. */
export async function findIn(
  head: Uint8Array,
  body: LabBody,
  { pattern, is_regex, match_case, limit }: FindRequest,
  signal: AbortSignal
): Promise<FindResult> {
  const flags = match_case ? "g" : "gi"
  const plain = pattern.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")
  const expression = new RegExp(is_regex ? pattern : plain, flags)
  const found: FindMatch[] = []
  // Pieces overlap, so that a match across an edge is found.
  const overlap = 256
  for (let at = 0; at < head.length + body.size; at += PIECE) {
    if (at % (PIECE * 16) === 0) await turn(signal)
    const inHead = head.subarray(at, at + PIECE + overlap)
    const from = Math.max(0, at - head.length)
    const inBody = body.read(
      from,
      Math.max(0, at + PIECE + overlap - head.length - from)
    )
    const text =
      new TextDecoder("latin1").decode(inHead) +
      new TextDecoder("latin1").decode(inBody)
    for (const match of text.matchAll(expression)) {
      if (match.index >= PIECE) break
      if (match[0] === "") continue
      if (found.length >= limit) return { matches: found, more: true }
      found.push({ offset: at + match.index, length: match[0].length })
    }
  }
  return { matches: found, more: false }
}

/**
 * Makes a source.
 *
 * @param options.count Rows at the start.
 * @param options.exchanges The newest rows, which are worth opening.
 * @param options.hasTotal Whether it counts its rows, which the engine may not do.
 */
export function createMemorySource({
  count,
  exchanges = LAB_EXCHANGES,
  hasTotal = true,
}: {
  count: number
  exchanges?: readonly LabExchange[]
  hasTotal?: boolean
}): MemorySource {
  let last = count
  let clock = 1
  const marks = new Map<number, Marks>()
  const listeners = new Set<() => void>()
  const orders = new Map<string, Uint32Array>()
  const undone = new Map<RecordedActionId, () => void>()
  const redone = new Map<RecordedActionId, () => void>()

  const specialOf = (number: number): LabExchange | undefined =>
    exchanges[count - number]
  const tell = () => listeners.forEach((listener) => listener())
  const marksOf = (number: number) => marks.get(number) ?? NO_MARKS

  const responseOf = (number: number): LabBody => {
    const special = specialOf(number)
    if (special) return special.responseBody
    const type = pick(TYPES, mix(number + 5))
    const name = `Item ${number}`
    if (type.startsWith("image")) return bodyOf(Uint8Array.of(137, 80, 78, 71))
    return bodyOf(
      type.startsWith("text")
        ? `<!doctype html><title>${name}</title><h1>${name}</h1><p>Text</p>`
        : JSON.stringify({ id: number, name, tags: ["lab"], price: 9.5 })
    )
  }

  const rowOf = (number: number): TrafficRow => {
    const special = specialOf(number)
    const { color, tags, notes, changed } = marksOf(number)
    const noise = mix(number)
    const status =
      special === undefined ? pick(STATUSES, noise) : (special.status ?? 200)
    return {
      id: idOf(number),
      started: START + number * 137,
      changed,
      actor: { kind: "user", name: null },
      duration_ms: status === null ? null : noise % 900,
      port: 443,
      status,
      request_size: special?.requestBody?.size ?? 0,
      response_size: status === null ? null : responseOf(number).size,
      has_credentials: noise % 3 === 0,
      color,
      tags,
      notes: notes.length,
      context: {
        number,
        source: pick(SOURCES, noise >>> 3),
        identity: noise % 4 === 0 ? "Buyer A" : null,
        in_scope: noise % 11 !== 0,
        ...special?.context,
      },
      traffic: {
        untrusted_content: {
          scheme: "https",
          host: pick(HOSTS, noise >>> 5),
          method: pick(METHODS, noise >>> 7),
          path: `${pick(PATHS, noise >>> 9)}${number}`,
          query: noise % 5 === 0 ? `page=${number % 40}` : null,
          request_type: null,
          response_type: status === null ? null : pick(TYPES, mix(number + 5)),
          redirect: null,
          title: null,
          grpc_method: null,
          ...special?.text,
        },
      },
    }
  }

  const keyOf = (field: SortField, number: number): number => {
    const row = rowOf(number)
    const text = row.traffic.untrusted_content
    switch (field) {
      case "time":
        return number
      case "status":
        return row.status ?? -1
      case "duration":
        return row.duration_ms ?? -1
      case "response.size":
        return row.response_size ?? -1
      case "method":
        return METHODS.indexOf(text.method)
      case "host":
        return HOSTS.indexOf(text.host ?? "")
      case "response.type":
        return TYPES.indexOf(text.response_type ?? "")
      case "path":
        return PATHS.findIndex((path) => text.path.startsWith(path))
    }
  }

  const orderOf = (field: SortField): Uint32Array => {
    const name = `${field} ${last}`
    const known = orders.get(name)
    if (known) return known
    const keys = new Float64Array(last)
    for (let number = 1; number <= last; number += 1) {
      keys[number - 1] = (keyOf(field, number) + 1) * 4_194_304 + number
    }
    keys.sort()
    const order = Uint32Array.from(keys, (key) => key % 4_194_304)
    orders.set(name, order)
    return order
  }

  const matches = (row: TrafficRow, words: readonly string[]) => {
    const { host, method, path, response_type } = row.traffic.untrusted_content
    const values: Readonly<Record<string, string>> = {
      host: host ?? "",
      method,
      path,
      status: String(row.status),
      type: response_type ?? "",
      tag: row.tags.join(" "),
    }
    return words.every((word) => {
      const [field = "", value] = word.split(/[:~]/, 2)
      const text =
        value === undefined ? Object.values(values).join(" ") : values[field]
      return (text ?? "").toLowerCase().includes((value ?? field).toLowerCase())
    })
  }

  const search = async (request: SearchRequest, signal: AbortSignal) => {
    await turn(signal)
    const { query, sort, cursor, skip, limit } = request
    const words = query.split(/\s+/).filter((word) => word !== "")
    const isNewestFirst =
      sort === null || (sort.field === "time" && sort.descending)
    const page = {
      newest_first: isNewestFirst,
      indexing: false,
      unreadable: [],
    }
    if (words.length > 0) {
      const rows: TrafficRow[] = []
      let number = cursor === null ? last : Number(cursor)
      const end = Math.max(0, number - SCANNED_ROWS)
      for (; number > end && rows.length < limit; number -= 1) {
        const row = rowOf(number)
        if (matches(row, words)) rows.push(row)
      }
      return {
        ...page,
        rows,
        next_cursor: number > 0 ? String(number) : null,
        total: null,
      }
    }
    const total = hasTotal ? last : null
    if (isNewestFirst) {
      const start = (cursor === null ? last : Number(cursor)) - skip
      const size = Math.max(0, Math.min(limit, start))
      return {
        ...page,
        rows: Array.from({ length: size }, (_, index) => rowOf(start - index)),
        next_cursor: start - size > 0 ? String(start - size) : null,
        total,
      }
    }
    const order = orderOf(sort.field)
    const start = (cursor === null ? 0 : Number(cursor)) + skip
    const size = Math.max(0, Math.min(limit, order.length - start))
    return {
      ...page,
      rows: Array.from({ length: size }, (_, index) => {
        const place = start + index
        return rowOf(
          order[sort.descending ? order.length - 1 - place : place] ?? 1
        )
      }),
      next_cursor: start + size < order.length ? String(start + size) : null,
      total,
    }
  }

  const headsOf = (number: number) => {
    const special = specialOf(number)
    const row = rowOf(number)
    const { method, host, path, query, response_type } =
      row.traffic.untrusted_content
    const target = query === null ? path : `${path}?${query}`
    const request = `${method} ${target} HTTP/1.1\r\nHost: ${host ?? ""}\r\nUser-Agent: ${USER_AGENT}\r\n${special?.requestHeaders ?? ""}\r\n`
    const response =
      row.status === null
        ? null
        : `${statusLine(row.status)}\r\nContent-Type: ${response_type ?? ""}\r\nServer: nginx\r\n${special?.responseHeaders ?? ""}\r\n`
    return {
      request: bytesOf(request),
      sent:
        special?.sentHeaders === undefined
          ? null
          : bytesOf(`${request.slice(0, -2)}${special.sentHeaders}\r\n`),
      delivered: null,
      response: response === null ? null : bytesOf(response),
    }
  }

  const storedBody = async (
    number: number,
    side: SideInput,
    isDecoded: boolean
  ) => {
    const special = specialOf(number)
    if (side === "request" || side === "sent")
      return special?.requestBody ?? bodyOf("")
    const body = responseOf(number)
    if (!special?.isCompressed || isDecoded) return body
    const plain = new Blob([
      body.read(0, body.size) as Uint8Array<ArrayBuffer>,
    ]).stream()
    const packed = plain.pipeThrough(new CompressionStream("gzip"))
    return bodyOf(new Uint8Array(await new Response(packed).arrayBuffer()))
  }

  const record = (changes: readonly { number: number; to: Marks }[]) => {
    const action: RecordedActionId = `act_${clock}`
    const from = changes.map(({ number }) => ({ number, to: marksOf(number) }))
    const apply = (list: readonly { number: number; to: Marks }[]) => () => {
      clock += 1
      for (const { number, to } of list)
        marks.set(number, { ...to, changed: clock })
      tell()
    }
    apply(changes)()
    undone.set(action, apply(from))
    redone.set(action, apply(changes))
    return action
  }

  const details = async (
    id: ExchangeId,
    signal: AbortSignal
  ): Promise<ExchangeDetails> => {
    await turn(signal)
    const number = numberOf(id)
    const { redirect, host } = rowOf(number).traffic.untrusted_content
    return {
      protocol: "http/1.1",
      ip: "192.0.2.10",
      timings: {
        reused: false,
        connected: 12,
        secured: 31,
        first_sent: 32,
        last_sent: 33,
        first_received: 120,
        finished: 148,
      },
      is_encrypted: true,
      tls: {
        version: "1.3",
        cipher: "TLS13_AES_128_GCM_SHA256",
        key_exchange: "X25519",
        protocol: "http/1.1",
        sent_name: true,
        subject: host,
        issuer: "Shop Test CA",
        valid_until: START + 86_400_000 * 30,
        problems:
          number % 2 === 0
            ? []
            : ["The certificate is signed by an unknown authority."],
      },
      redirects:
        redirect === null
          ? []
          : [
              { id, status: 302, url: `https://${host ?? ""}/` },
              { id: null, status: 200, url: redirect },
            ],
      outcome: "complete",
      failure: null,
      interim: number % 2 === 0 ? [] : [103],
      trailers:
        number % 2 === 0 ? [] : [{ name: "Server-Timing", value: "db;dur=4" }],
      outside: null,
      initiator: {
        process: "browser.exe",
        device: null,
        referrer: `${addressOf("www.shop.test")}/`,
      },
    }
  }

  return {
    arrive: (added) => {
      last += added
      tell()
    },
    search,
    get: async (id, signal): Promise<TrafficGetOutput> => {
      await turn(signal)
      const number = numberOf(id)
      const { notes, pins } = marksOf(number)
      const heads = headsOf(number)
      const message = async (side: SideInput, head: Uint8Array) => {
        const { size } = await storedBody(number, side, false)
        return {
          head: { untrusted_content: encode(head) },
          body_size: size,
          wire_size: size + head.length,
          completeness: "complete" as const,
        }
      }
      return {
        row: rowOf(number),
        request: await message("request", heads.request),
        response: heads.response && (await message("response", heads.response)),
        sent: heads.sent && (await message("sent", heads.sent)),
        delivered: null,
        notes,
        evidence: pins.map(({ id: pin, note }) => ({
          id: pin,
          note,
          created: START,
          actor: { kind: "user", name: null },
        })),
        body: null,
      }
    },
    read: async (id, { side, decoded, offset, length }, signal) => {
      await turn(signal)
      const body = await storedBody(numberOf(id), side, decoded)
      const size = Math.min(
        length ?? PIECE,
        PIECE,
        Math.max(0, body.size - offset)
      )
      return {
        offset,
        length: size,
        more: offset + size < body.size,
        damaged: false,
        content: { untrusted_content: encode(body.read(offset, size)) },
      }
    },
    details,
    messages: async (id, after, signal) => {
      await turn(signal)
      const all = specialOf(numberOf(id))?.stream ?? []
      const messages = all
        .filter(({ position }) => position > after)
        .slice(0, STREAM_PAGE)
      const end = messages.at(-1)?.position ?? after
      const more = all.some(({ position }) => position > end)
      return { messages, more, is_closed: true }
    },
    headers: async (ids, columns, signal) => {
      await turn(signal)
      return ids.map((id) => {
        const heads = headsOf(numberOf(id))
        return columns.map(({ side, name }) => {
          const head = heads[side]
          return head === null
            ? null
            : valuesOf(readHead(head), name).join(", ") || null
        })
      })
    },
    find: async (request, signal) => {
      await turn(signal)
      const { id, side, decoded } = request
      const number = numberOf(id)
      const head = headsOf(number)[side] ?? bytesOf("")
      const body = await storedBody(number, side, decoded)
      return findIn(head, body, request, signal)
    },
    annotate: async (input) => {
      await turn()
      const changes = input.exchanges.map((id) => {
        const number = numberOf(id)
        const old = marksOf(number)
        const kept = (
          values: string[],
          remove: string[] = [],
          add: string[] = []
        ) => [
          ...new Set([
            ...values.filter((value) => !remove.includes(value)),
            ...add,
          ]),
        ]
        return {
          number,
          to: {
            ...old,
            color: input.color === "none" ? null : (input.color ?? old.color),
            tags: kept(old.tags, input.remove_tags, input.add_tags),
            notes: kept(old.notes, input.remove_notes, input.add_notes),
          },
        }
      })
      return { action: record(changes), changed: input.exchanges }
    },
    pin: async ({ exchange, note = "" }) => {
      await turn()
      const number = numberOf(exchange)
      const old = marksOf(number)
      const evidence = `evi_${number}x${clock}` as const
      const action = record([
        { number, to: { ...old, pins: [...old.pins, { id: evidence, note }] } },
      ])
      return { action, evidence }
    },
    unpin: async ({ evidence }) => {
      await turn()
      const number = parseInt(evidence.slice(4), 10)
      const old = marksOf(number)
      const pins = old.pins.filter(({ id }) => id !== evidence)
      return { action: record([{ number, to: { ...old, pins } }]), evidence }
    },
    undo: async (action) => {
      await turn()
      undone.get(action)?.()
    },
    redo: async (action) => {
      await turn()
      redone.get(action)?.()
    },
    check: async (text, signal) => {
      await turn(signal)
      const problems = [...text.matchAll(/([a-z.]+)[:~]/g)]
        .filter(([, field = ""]) => !FIELDS.includes(field))
        .map(({ 1: field = "", index }): ProblemOutput => {
          const range = { start: index, end: index + field.length }
          const near = FIELDS.find(
            (name) => lettersOf(name) === lettersOf(field)
          )
          return {
            code: "unknown_field",
            message: `No field is called "${field}".`,
            range,
            fix: near === undefined ? null : { range, text: near },
          }
        })
      return { normalized: problems.length === 0 ? text : null, problems }
    },
    complete: async (text, cursor, signal): Promise<QueryCompleteOutput> => {
      await turn(signal)
      const start = text.lastIndexOf(" ", cursor - 1) + 1
      const typed = text.slice(start, cursor)
      return {
        range: { start, end: cursor },
        suggestions: FIELDS.filter(
          (field) => field.startsWith(typed) && typed !== ""
        ).map((field) => ({
          text: `${field}:`,
          kind: "field",
          help: `Requests by ${field}`,
        })),
      }
    },
    watch: (hear) => {
      listeners.add(hear)
      return () => listeners.delete(hear)
    },
  }
}
