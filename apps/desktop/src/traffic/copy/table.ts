/** Writes rows for other programs, so that no value can act there. */
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import type { TrafficRow } from "../source.ts"

// A spreadsheet runs a cell that starts with one of these. The full-width forms count too.
const FORMULA = /^[\s'"]*[=+\-@\uff1d\uff0b\uff0d\uff20]/u

/**
 * Writes one value as a spreadsheet cell.
 *
 * Tabs and line ends become labels, because each of them would start a new cell that could hold a
 * formula. A value that would be a formula gets an apostrophe, which spreadsheets take as text.
 */
export function cellOf(value: string | number | null): string {
  if (value === null) return ""
  if (typeof value === "number") return String(value)
  const line = inert(value, 32_000)
  return FORMULA.test(line) ? `'${line}` : line
}

/** Writes an international name as its ASCII form, when it has one. */
function asciiHost(host: string): string {
  // A name with one of these characters would be read as an address with other parts.
  if (/^\p{ASCII}*$/u.test(host) || /[/\\?#@:%]/.test(host)) return host
  try {
    return new URL(`http://${host}`).hostname
  } catch {
    return host
  }
}

/** Writes an address as plain ASCII, with everything unusual percent-encoded. */
export function urlOf({ traffic, port }: TrafficRow): string {
  const { scheme, host, path, query } = traffic.untrusted_content
  const usual = scheme === "https" || scheme === "wss" ? 443 : 80
  const encode = (text: string) =>
    Array.from(text, (character) =>
      /[\x21-\x7e]/.test(character)
        ? character
        : Array.from(
            new TextEncoder().encode(character),
            (byte) => `%${byte.toString(16).toUpperCase().padStart(2, "0")}`
          ).join("")
    ).join("")
  const name = encode(asciiHost(host ?? ""))
  const isAddress = name.includes(":") && !name.startsWith("[")
  return [
    `${encode(scheme ?? "http")}://`,
    isAddress ? `[${name}]` : name,
    port === null || port === usual ? "" : `:${port}`,
    encode(path),
    query === null ? "" : `?${encode(query)}`,
  ].join("")
}

/** One column of an export. */
type ExportColumn = readonly [
  name: string,
  read: (row: TrafficRow) => string | number | null,
]

const EXPORT_COLUMNS: readonly ExportColumn[] = [
  ["id", (row) => row.id],
  ["time", (row) => new Date(row.started).toISOString()],
  ["method", (row) => row.traffic.untrusted_content.method],
  ["url", urlOf],
  ["status", (row) => row.status],
  ["type", (row) => row.traffic.untrusted_content.response_type],
  ["size", (row) => row.response_size],
  ["duration_ms", (row) => row.duration_ms],
  ["source", (row) => row.context.source],
  ["identity", (row) => row.context.identity],
  ["color", (row) => row.color],
  ["tags", (row) => row.tags.join(", ")],
]

/** Writes rows as tab-separated text with a header line, which every spreadsheet pastes as cells. */
export function spreadsheetOf(rows: readonly TrafficRow[]): string {
  const lines = rows.map((row) =>
    EXPORT_COLUMNS.map(([, read]) => cellOf(read(row))).join("\t")
  )
  return [EXPORT_COLUMNS.map(([name]) => name).join("\t"), ...lines].join("\n")
}

/** Writes rows as JSON in which every unusual character is escaped. */
export function jsonOf(rows: readonly TrafficRow[]): string {
  const values = rows.map((row) =>
    Object.fromEntries(EXPORT_COLUMNS.map(([name, read]) => [name, read(row)]))
  )
  return JSON.stringify(values, null, 2).replace(
    /[^\x20-\x7e\n]/g,
    (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`
  )
}
