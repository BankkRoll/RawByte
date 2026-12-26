/**
 * Stands in for the part of the engine that fills in variables, applies fixes and asks the gate. It
 * knows only what the lab needs.
 */
import { bytesOf } from "@/traffic/format/bytes"

import { USER_AGENT } from "../traffic/messages"
import type {
  AppliedFix,
  Check,
  Decision,
  Draft,
  FixId,
  KnownVariable,
  Mark,
  NamedHost,
  UsedVariable,
} from "@/replay/source"

/** Values that requests of the lab can use. The secret one has no value anywhere in the app. */
export const VARIABLES: readonly KnownVariable[] = [
  {
    name: "base.version",
    origin: "environment",
    is_secret: false,
    value: "v1",
  },
  { name: "order.id", origin: "environment", is_secret: false, value: "1042" },
  { name: "admin.token", origin: "identity", is_secret: true, value: null },
  {
    name: "login.response.json.id",
    origin: "response",
    is_secret: false,
    value: "u-7",
  },
  { name: "signature", origin: "script", is_secret: true, value: null },
  {
    name: "random.uuid",
    origin: "generated",
    is_secret: false,
    value: "3f0c9a52-6f0e-4c7b-9d1e-2a8b6c4d5e6f",
  },
]

/** Turns bytes into one character each, so that places in the text are places in the bytes. */
export function charsOf(bytes: Uint8Array): string {
  let text = ""
  for (let at = 0; at < bytes.length; at += 32_768) {
    text += String.fromCharCode(...bytes.subarray(at, at + 32_768))
  }
  return text
}

/** Turns the characters back into bytes. */
export const bytesFrom = (chars: string): Uint8Array =>
  Uint8Array.from(chars, (char) => char.charCodeAt(0))

/** A message that remembers which of its parts were not typed. */
class Marked {
  text: string
  marks: Mark[] = []

  constructor(text: string) {
    this.text = text
  }

  replace(start: number, end: number, value: string, kind: Mark["kind"]) {
    this.text = this.text.slice(0, start) + value + this.text.slice(end)
    const shift = value.length - (end - start)
    this.marks = this.marks.map((mark) =>
      mark.offset >= end ? { ...mark, offset: mark.offset + shift } : mark
    )
    this.marks.push({ offset: start, length: value.length, kind })
  }
}

function fillVariables(message: Marked): UsedVariable[] {
  const used: UsedVariable[] = []
  let at = 0
  for (;;) {
    const found = /(\\?)\{\{([^{}]*)\}\}/g
    found.lastIndex = at
    const match = found.exec(message.text)
    if (!match) return used
    const [whole, escape, inside = ""] = match
    const end = match.index + whole.length
    if (escape) {
      message.text =
        message.text.slice(0, match.index) + message.text.slice(match.index + 1)
      at = end - 1
      continue
    }
    const text = inside.trim()
    const known = VARIABLES.find(({ name }) => name === text)
    used.push({
      text,
      state: known ? "ready" : "missing",
      source: known ? known.origin : "No variable has this name.",
      is_secret: known?.is_secret ?? false,
    })
    if (!known) {
      at = end
      continue
    }
    const value = known.value ?? `{{${known.name}}}`
    const kind = known.is_secret ? "label" : "value"
    message.replace(match.index, end, value, kind)
    at = match.index + value.length
  }
}

const endOfHead = (text: string) => {
  const end = /\r?\n\r?\n/.exec(text)
  return end ? { start: end.index, body: end.index + end[0].length } : null
}

const FIXERS: Readonly<
  Record<FixId, (message: Marked, draft: Draft) => AppliedFix | null>
> = {
  line_ends: (message, { protocol }) => {
    if (protocol === "http2") return null
    const head = endOfHead(message.text)?.body ?? message.text.length
    const lone = [
      ...message.text.slice(0, head).matchAll(/(?<!\r)\n/g),
    ].toReversed()
    for (const { index } of lone) {
      message.replace(index, index + 1, "\r\n", "fix")
    }
    return lone.length === 0
      ? null
      : { id: "line_ends", before: `${lone.length} LF`, after: "CRLF" }
  },
  head_end: (message) => {
    if (endOfHead(message.text)) return null
    const { length } = message.text
    const added = message.text.endsWith("\n") ? "\r\n" : "\r\n\r\n"
    message.replace(length, length, added, "fix")
    return { id: "head_end", before: null, after: "an empty line" }
  },
  host: (message, { protocol, target }) => {
    const head = message.text.slice(0, endOfHead(message.text)?.start)
    const name = protocol === "http2" ? ":authority" : "Host"
    if (new RegExp(`(^|\\n)${name}:`, "i").test(head)) return null
    const start = protocol === "http2" ? 0 : message.text.indexOf("\n") + 1
    message.replace(start, start, `${name}: ${target.host}\r\n`, "fix")
    return { id: "host", before: null, after: target.host }
  },
  content_length: (message) => {
    const end = endOfHead(message.text)
    if (!end) return null
    const head = message.text.slice(0, end.start)
    const size = String(message.text.length - end.body)
    if (/\ntransfer-encoding:/i.test(head)) return null
    const [first, ...more] = head.matchAll(
      /(\ncontent-length:[ \t]*)([^\r\n]*)/gi
    )
    if (more.length > 0) return null
    if (!first) {
      if (size === "0") return null
      const line = `\r\nContent-Length: ${size}`
      message.replace(end.start, end.start, line, "fix")
      return { id: "content_length", before: null, after: size }
    }
    const [, name = "", before = ""] = first
    if (before.trim() === size) return null
    const start = first.index + name.length
    message.replace(start, start + before.length, size, "fix")
    return { id: "content_length", before, after: size }
  },
}

const IN_SCOPE = /(^|\.)shop\.test$/

/** Whether the lab program allows a host. */
export const isInScope = (host: string): boolean =>
  IN_SCOPE.test(host.replace(/:\d+$/, "").toLowerCase())

const ruleFor = (host: string) =>
  isInScope(host)
    ? "Rule: *.shop.test is in scope."
    : "No rule includes this host."

function decide(text: string, { target }: Draft): Decision {
  const head = text.slice(0, endOfHead(text)?.start)
  const hosts = [
    ...head.matchAll(
      /(?:^|\n)(host|:authority|x-forwarded-host):[ \t]*([^\r\n]*)/gi
    ),
  ].map(([, place = "", name = ""]): NamedHost => ({
    place,
    name,
    is_allowed: isInScope(name),
    reason: ruleFor(name),
  }))
  const isBlocked =
    !isInScope(target.host) || hosts.some(({ is_allowed }) => !is_allowed)
  const asks = /^(DELETE |:method: DELETE)/m.test(head)
  const inside = text.matchAll(/\n[A-Z]+ \S+ HTTP\/1\.[01]\r?\n/g)
  return {
    verdict: isBlocked ? "blocked" : asks ? "asks" : "allowed",
    destination: `${target.host}:${target.port}`,
    address: isInScope(target.host) ? "192.0.2.10" : null,
    reason:
      isInScope(target.host) && isBlocked
        ? "Another host in the message is out of scope."
        : asks
          ? "This request can delete data."
          : ruleFor(target.host),
    hosts,
    requests: 1 + [...inside].length,
    has_reduced_checks: false,
  }
}

/** Says what would be sent for a draft. */
export function checkDraft(draft: Draft): Check {
  const message = new Marked(charsOf(draft.message))
  const variables = draft.is_raw ? [] : fillVariables(message)
  const fixes: AppliedFix[] = []
  if (!draft.is_raw) {
    for (const id of [
      "line_ends",
      "head_end",
      "host",
      "content_length",
    ] as const) {
      const fix = draft.fixes[id] ? FIXERS[id](message, draft) : null
      if (fix) fixes.push(fix)
    }
  }
  const isReady = variables.every(({ state }) => state === "ready")
  return {
    message: isReady
      ? {
          bytes: bytesFrom(message.text),
          marks: message.marks.sort((a, b) => a.offset - b.offset),
        }
      : null,
    fixes,
    added_headers: [],
    variables,
    decision: decide(message.text, draft),
  }
}

/** Escapes braces of captured text, so that a server cannot make anybody fill in its variables. */
export const quoted = (message: Uint8Array): Uint8Array =>
  bytesFrom(charsOf(message).replaceAll("{{", "\\{{"))

/** Writes a request as text. */
export const requestOf = (
  method: string,
  path: string,
  fields: readonly string[] = [],
  body = ""
): Uint8Array =>
  bytesOf(
    [
      `${method} ${path} HTTP/1.1`,
      ...fields,
      `User-Agent: ${USER_AGENT}`,
      "",
      body,
    ].join("\r\n")
  )
