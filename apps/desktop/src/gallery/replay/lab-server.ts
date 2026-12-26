/** The made-up servers that answer Replay in the lab. Nothing reaches a network. */
import type { ExchangeId } from "@/traffic/source"

import { addressOf, bodyOf, type LabBody } from "../traffic/messages"

/** What a server does with a request. */
export type LabAnswer =
  | {
      status: number
      fields: readonly string[]
      body: LabBody
      duration: number
      /** Where a redirect leads. */
      location?: string
    }
  | {
      /** The connection fails. */
      reason: string
      /** Share of the request that had left, from 0 to 1, as a range. */
      sent: readonly [number, number]
    }

/** One stored request with its answer. */
export type LabRecord = {
  id: ExchangeId
  method: string
  scheme: "http" | "https"
  host: string
  port: number
  path: string
  at: number
  request: Uint8Array
  answer: LabAnswer | null
}

const LARGE_RECORD = 64
/** Size of the large answer, in bytes. */
export const LARGE_SIZE = 10_485_760

function largeBody(): LabBody {
  const lines = LARGE_SIZE / LARGE_RECORD
  const line = (index: number) => {
    const start = index === 0 ? "[" : " "
    const end = index === lines - 1 ? "]" : ","
    return `${start}{"id":${String(index).padStart(8, "0")},"name":"order"}${end}`
      .padEnd(LARGE_RECORD - 1)
      .concat("\n")
  }
  return {
    size: LARGE_SIZE,
    read: (offset, length) => {
      const first = Math.floor(offset / LARGE_RECORD)
      const end = Math.min(LARGE_SIZE, offset + length)
      if (end <= offset) return new Uint8Array()
      const count = Math.ceil(end / LARGE_RECORD) - first
      const text = Array.from({ length: count }, (_, index) =>
        line(first + index)
      ).join("")
      const from = offset - first * LARGE_RECORD
      return new TextEncoder().encode(text).slice(from, from + end - offset)
    },
  }
}

const HOSTILE_BODY = `<!doctype html><title>Done \u202Ednes ylno</title>
<script>document.title="owned"</script>
<img src="${addressOf("tracker.test")}/x.png" onerror="alert(1)">
<h1>{{admin.token}}</h1>\x1b[2J
`

/**
 * Answers a request.
 *
 * @param turn Counts the requests, so that each answer has another time.
 */
export function answerFor(
  method: string,
  path: string,
  request: string,
  turn: number
): LabAnswer {
  const plain = path.replace(/\?.*$/, "")
  const date = `Date: Fri, 25 Dec 2026 09:00:${String(turn % 60).padStart(2, "0")} GMT`
  const json = (status: number, value: unknown): LabAnswer => ({
    status,
    fields: [date, "Content-Type: application/json"],
    body: bodyOf(JSON.stringify(value, null, 2)),
    duration: 80 + ((turn * 37) % 60),
  })
  switch (plain) {
    case "/drop":
      return {
        reason: "The server closed the connection before it answered.",
        sent: [0.4, 0.8],
      }
    case "/refused":
      return { reason: "The server refused the connection.", sent: [0, 0] }
    case "/redirect":
    case "/redirect-out":
      return {
        status: 302,
        fields: [date],
        body: bodyOf(""),
        duration: 30,
        location:
          plain === "/redirect"
            ? `${addressOf("api.shop.test")}/v1/orders/7`
            : `${addressOf("other.test")}/collect?from=shop`,
      }
    case "/large":
      return {
        status: 200,
        fields: [date, "Content-Type: application/json"],
        body: largeBody(),
        duration: 640,
      }
    case "/hostile":
      return {
        status: 200,
        fields: [
          date,
          "Content-Type: text/html",
          "X-Note: <b>Allowed</b> \u202Etxt",
        ],
        body: bodyOf(HOSTILE_BODY),
        duration: 41,
      }
    case "/live":
      return { status: 101, fields: [date], body: bodyOf(""), duration: 20 }
  }
  if (method === "DELETE") return json(200, { deleted: true, turn })
  if (plain.endsWith("/missing"))
    return json(404, { error: "not found", time: turn })
  if (request.includes("{{admin.token}}")) {
    return json(200, {
      id: plain.split("/").at(-1),
      owner: "admin",
      time: turn,
      items: [{ sku: "A-100", price: 19.9 }],
    })
  }
  return json(200, {
    id: plain.split("/").at(-1),
    owner: "buyer-a",
    time: turn,
    items: [],
  })
}
