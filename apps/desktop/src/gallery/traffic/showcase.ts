/** A normal visit to a shop, for the pictures of the app. Nothing in it is hostile. */
import { bodyOf, type LabExchange } from "./messages"

type Row = readonly [
  method: string,
  host: string,
  path: string,
  status: number,
  type: string,
  answer: string,
  extra?: { query?: string; sent?: string; headers?: string },
]

const JSON_TYPE = "application/json"
const SESSION =
  "Accept: application/json\r\nCookie: theme=dark; cart=c_2291\r\n"

const order = (id: number, customer: string, total: number, state = "paid") =>
  JSON.stringify({
    id,
    state,
    customer: { id: customer, name: customer === "u_310" ? "Mara" : "Jonas" },
    items: [
      { sku: "MUG-04", title: "Stone mug", quantity: 2, price: 14.5 },
      { sku: "TEE-11", title: "Heavy tee", quantity: 1, price: total - 29 },
    ],
    total,
    currency: "EUR",
  })

const script = (name: string, size: number) =>
  `/*! ${name} */\n${"0".repeat(size)}`

const ROWS: readonly Row[] = [
  [
    "GET",
    "api.shop.test",
    "/v1/orders/1042",
    200,
    JSON_TYPE,
    order(1042, "u_310", 67.9),
    { query: "expand=items", headers: SESSION },
  ],
  [
    "GET",
    "api.shop.test",
    "/v1/orders",
    200,
    JSON_TYPE,
    JSON.stringify({ orders: [{ id: 1042 }, { id: 1017 }], next: null }),
    { query: "limit=20", headers: SESSION },
  ],
  [
    "POST",
    "api.shop.test",
    "/v1/checkout",
    201,
    JSON_TYPE,
    order(1042, "u_310", 67.9, "open"),
    {
      sent: '{"cart":"c_2291","payment":"card","shipping":"standard"}',
      headers: `Content-Type: application/json\r\n${SESSION}`,
    },
  ],
  [
    "PUT",
    "api.shop.test",
    "/v1/cart/items/MUG-04",
    200,
    JSON_TYPE,
    '{"cart":"c_2291","items":2,"total":67.9}',
    { sent: '{"quantity":2}' },
  ],
  [
    "POST",
    "api.shop.test",
    "/v1/cart/items",
    201,
    JSON_TYPE,
    '{"cart":"c_2291","items":1,"total":14.5}',
    { sent: '{"sku":"MUG-04","quantity":1}' },
  ],
  [
    "GET",
    "cdn.shop.test",
    "/img/stone-mug.webp",
    200,
    "image/webp",
    "0".repeat(48_213),
  ],
  [
    "GET",
    "api.shop.test",
    "/v1/products/MUG-04",
    200,
    JSON_TYPE,
    '{"sku":"MUG-04","title":"Stone mug","price":14.5,"stock":38}',
  ],
  [
    "GET",
    "www.shop.test",
    "/products/stone-mug",
    200,
    "text/html; charset=utf-8",
    `<!doctype html><title>Stone mug</title>${" ".repeat(18_400)}`,
  ],
  [
    "GET",
    "api.shop.test",
    "/v1/search",
    200,
    JSON_TYPE,
    '{"results":[{"sku":"MUG-04"},{"sku":"MUG-09"}],"total":2}',
    { query: "q=mug&sort=price" },
  ],
  [
    "GET",
    "api.shop.test",
    "/v1/admin/reports",
    403,
    JSON_TYPE,
    '{"error":"forbidden"}',
  ],
  [
    "GET",
    "api.shop.test",
    "/v1/me",
    200,
    JSON_TYPE,
    '{"id":"u_310","name":"Mara","role":"buyer"}',
  ],
  [
    "POST",
    "accounts.shop.test",
    "/session",
    200,
    JSON_TYPE,
    '{"user":"u_310","expires_in":3600}',
    { sent: '{"email":"mara@shop.test","remember":true}' },
  ],
  [
    "POST",
    "accounts.shop.test",
    "/session",
    401,
    JSON_TYPE,
    '{"error":"wrong email or code"}',
    { sent: '{"email":"mara@shop.test","remember":false}' },
  ],
  [
    "GET",
    "accounts.shop.test",
    "/login",
    200,
    "text/html; charset=utf-8",
    `<!doctype html><title>Sign in</title>${" ".repeat(9_100)}`,
  ],
  [
    "GET",
    "cdn.shop.test",
    "/assets/app.4f1c.js",
    200,
    "text/javascript",
    script("app", 212_480),
  ],
  [
    "GET",
    "cdn.shop.test",
    "/assets/app.9a02.css",
    200,
    "text/css",
    script("style", 38_912),
  ],
  ["GET", "cdn.shop.test", "/assets/logo.svg", 304, "image/svg+xml", ""],
  [
    "GET",
    "api.shop.test",
    "/v1/config",
    200,
    JSON_TYPE,
    '{"currency":"EUR","locales":["en","de"],"reviews":true}',
  ],
  [
    "GET",
    "www.shop.test",
    "/",
    200,
    "text/html; charset=utf-8",
    `<!doctype html><title>Shop</title>${" ".repeat(24_700)}`,
  ],
  ["GET", "shop.test", "/", 301, "text/html", ""],
  [
    "GET",
    "api.shop.test",
    "/v1/recommendations",
    500,
    JSON_TYPE,
    '{"error":"internal","request":"r_7c1e"}',
  ],
  [
    "GET",
    "api.shop.test",
    "/v1/categories",
    200,
    JSON_TYPE,
    '{"categories":["Kitchen","Clothing","Paper"]}',
  ],
]

/** The visit, newest first. */
export const SHOWCASE_EXCHANGES: readonly LabExchange[] = ROWS.map(
  ([method, host, path, status, type, answer, extra = {}]) => ({
    text: {
      method,
      host,
      path,
      query: extra.query ?? null,
      request_type: extra.sent === undefined ? null : JSON_TYPE,
      response_type: type,
    },
    status,
    context: { in_scope: true },
    ...(extra.headers !== undefined && { requestHeaders: extra.headers }),
    ...(extra.sent !== undefined && { requestBody: bodyOf(extra.sent) }),
    responseHeaders: "Cache-Control: no-store\r\n",
    responseBody: bodyOf(answer),
  })
)
