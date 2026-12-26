/** Made-up traffic of the proxy, some of it hostile. */
import type { ItemKind } from "@/capture/source"

import { bodyOf, type LabExchange } from "../traffic/messages"

const TIME = Date.UTC(2026, 0, 15, 9, 30)
const MESSAGES = 230

const message = (position: number) => {
  const isSent = position % 2 === 1
  const text =
    position === 2
      ? '{"text":"\u202e<img src=x onerror=alert(1)>"}'
      : `{"number":${position}}`
  return {
    position,
    time: TIME + position * 40,
    direction: isSent ? ("sent" as const) : ("received" as const),
    size: position === 3 ? 90_000 : text.length,
    completeness:
      position === 3 ? ("size_limit" as const) : ("complete" as const),
    is_cut: position === 3,
    traffic: {
      untrusted_content: {
        kind: "text",
        content: { encoding: "text" as const, text },
      },
    },
  }
}

/** The newest rows of the lab while its proxy runs: a WebSocket, and a request that was changed. */
export const CAPTURED_EXCHANGES: readonly LabExchange[] = [
  {
    text: {
      host: "chat.shop.test",
      method: "GET",
      path: "/socket",
      query: null,
    },
    status: 101,
    responseBody: bodyOf(""),
    stream: Array.from({ length: MESSAGES }, (_, index) => message(index + 1)),
  },
  {
    text: { host: "api.shop.test", method: "GET", path: "/v1/orders" },
    status: 200,
    sentHeaders: "X-Changed: yes\r\n",
    responseBody: bodyOf("{}"),
  },
]

/** One made-up item, before the proxy numbers it. */
export type SampleItem = {
  kind: ItemKind
  host: string
  method?: string
  path?: string
  status?: string
  content: string | Uint8Array
  isHttp2?: boolean
  /** Whether the content is complete. */
  isEditable?: boolean
  /** Milliseconds until the browser gives up. */
  patience?: number
}

/** Items of every kind. */
export const WAITING: Readonly<Record<string, SampleItem>> = {
  request: {
    kind: "request",
    host: "api.shop.test",
    method: "POST",
    path: "/v1/orders",
    content:
      'POST /v1/orders HTTP/1.1\r\nHost: api.shop.test\r\nContent-Length: 12\r\n\r\n{"amount":1}',
  },
  http2: {
    kind: "request",
    host: "www.shop.test",
    method: "GET",
    path: "/cart",
    content:
      ":method: GET\r\n:scheme: https\r\n:authority: www.shop.test\r\n:path: /cart\r\n\r\n",
    isHttp2: true,
  },
  response: {
    kind: "response",
    host: "api.shop.test",
    status: "200",
    content: "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
  },
  message: {
    kind: "message_to_browser",
    host: "chat.shop.test",
    content: '{"text":"hello"}',
  },
  outside: {
    kind: "outside",
    host: "elsewhere.test",
    method: "GET",
    content: "",
    isEditable: false,
  },
  impatient: {
    kind: "request",
    host: "slow.shop.test",
    method: "GET",
    path: "/",
    content: "GET / HTTP/1.1\r\nHost: slow.shop.test\r\n\r\n",
    patience: 9_000,
  },
  hostile: {
    kind: "request",
    host: "xn--pple-43d.test",
    method: "GET<b>",
    path: `/\u202e</h3><script>alert(1)</script>/${"long".repeat(400)}`,
    content: "GET /\u202e<script>alert(1)</script> HTTP/1.1\r\n\r\n",
  },
}
