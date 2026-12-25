import { expect, test } from "vitest"

import { findRemoteHosts } from "./offline-assets.ts"

test.each([
  ['fetch("https://cdn.example.com/x.js")', ["cdn.example.com"]],
  ['new WebSocket("wss://live.example.com")', ["live.example.com"]],
  ["@import url(//fonts.example.com/a.css)", ["fonts.example.com"]],
  ['<script src="//evil.example.com/a.js">', ["evil.example.com"]],
  ["HTTPS://CDN.Example.com/a HTTPS://cdn.example.com/b", ["cdn.example.com"]],
  ["https://react.dev.example.com/", ["react.dev.example.com"]],
])("finds the host in %s", (text, hosts) => {
  expect(findRemoteHosts(text)).toEqual(hosts)
})

test.each([
  'xmlns="http://www.w3.org/2000/svg"',
  "https://react.dev/errors/1",
  "url(/assets/geist.woff2)",
  "a // comment",
])("accepts %s", (text) => {
  expect(findRemoteHosts(text)).toEqual([])
})
