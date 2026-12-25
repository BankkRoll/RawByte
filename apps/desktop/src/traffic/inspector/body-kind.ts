import type { Syntax } from "@rawbyte/ui/lib/message-syntax"

import { bytesOf } from "../format/bytes"
import { formatForm } from "../format/form"
import { formatJson, type Formatted } from "../format/json"
import { formatMarkup } from "../format/markup"
import { formTree, jsonTree, markupTree, type Tree } from "../format/tree"
import type { MessageView } from "../traffic-context"

/** The formats that the inspector can structure. */
export type BodyKind = "json" | "html" | "xml" | "form" | "plain"

const isSpace = (byte: number) =>
  byte === 0x20 || (byte >= 0x09 && byte <= 0x0d)

/**
 * Decides how to read a body. The content type decides, and the first character only when the type
 * says nothing useful.
 */
export function bodyKind(type: string | null, start: Uint8Array): BodyKind {
  const name = (type ?? "").split(";", 1)[0]?.trim().toLowerCase() ?? ""
  if (/^[\w.+-]+\/(?:[\w.-]+\+)?json$/.test(name)) return "json"
  if (name === "text/html" || name === "application/xhtml+xml") return "html"
  if (/[/+]xml$/.test(name)) return "xml"
  if (name === "application/x-www-form-urlencoded") return "form"
  if (!["", "text/plain", "application/octet-stream"].includes(name)) {
    return "plain"
  }
  const first = start.find((byte) => !isSpace(byte))
  return first === 0x7b || first === 0x5b ? "json" : "plain"
}

/** The colors that suit a kind of body. */
export const SYNTAXES: Readonly<Record<BodyKind, Syntax>> = {
  json: "json",
  html: "markup",
  xml: "markup",
  form: "plain",
  plain: "plain",
}

/** The view to open first. */
export function firstView(kind: BodyKind): MessageView {
  return kind === "plain" ? "raw" : "pretty"
}

/** Puts a body into its readable form. */
export function formatBody(
  kind: Exclude<BodyKind, "plain">,
  body: Uint8Array
): Generator<undefined, Formatted> {
  if (kind === "json") return formatJson(body)
  if (kind === "form") return formatForm(body)
  return formatMarkup(body)
}

/** Builds the tree of a body. */
export function treeOf(
  kind: Exclude<BodyKind, "plain">,
  body: Uint8Array
): Generator<undefined, Tree> {
  if (kind === "json") return jsonTree(body)
  if (kind === "form") return formTree(body)
  return markupTree(body)
}

/** Rewrites text as UTF-8, because the formats are read byte by byte. */
export function toUtf8(bytes: Uint8Array, charset: string): Uint8Array {
  return charset === "utf-8"
    ? bytes
    : bytesOf(new TextDecoder(charset).decode(bytes))
}
