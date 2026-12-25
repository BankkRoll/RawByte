import type * as React from "react"
import { WarningIcon } from "@phosphor-icons/react"
import { methodTone, Tag } from "@rawbyte/ui/components/tag"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { shownHost } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { t } from "@/messages"

import { type BuiltInColumn, isBuiltIn } from "./columns"
import { formatCount, formatDuration, formatSize, formatTime } from "./formats"
import { isMarkColor } from "./marks"
import type { TrafficRow } from "./source"

const METHOD_COLORS: Readonly<Record<string, string>> = {
  "method-read": "text-method-read",
  "method-write": "text-method-write",
  "method-delete": "text-method-delete",
  "method-other": "text-method-other",
}

/** Shows a request method in the color of its kind. */
export function Method({ method }: { method: string }) {
  return (
    <UntrustedText
      text={method}
      limit={40}
      hasTitle
      className={cn("truncate font-medium", METHOD_COLORS[methodTone(method)])}
    />
  )
}

/** Shows a response status. The number carries the meaning, and the color only repeats it. */
export function Status({ status }: { status: number }) {
  return (
    <span
      className={cn(
        "tabular-nums",
        status >= 500
          ? "text-destructive"
          : status >= 400
            ? "text-warning"
            : status >= 300
              ? "text-info"
              : status >= 200
                ? "text-success"
                : undefined
      )}
    >
      {status}
    </span>
  )
}

/**
 * Shows text that keeps its end when it has to be cut, because the end is what tells one host or
 * path from another.
 */
function KeepsEnd({
  text,
  cut,
  most,
}: {
  text: string
  /** Where the end starts. */
  cut: number
  /** Longest end to keep, in characters. */
  most: number
}) {
  const end = text.slice(Math.max(cut, text.length - most))
  const start = text.slice(0, text.length - end.length)
  return (
    <span className="flex min-w-0">
      {start !== "" && (
        <UntrustedText
          text={start}
          className={cn(
            "shrink-[1000] truncate",
            start.length > 3 && "min-w-[3ch]"
          )}
        />
      )}
      <span className="flex min-w-0 justify-end overflow-hidden">
        <UntrustedText text={end} className="shrink-0" />
      </span>
    </span>
  )
}

/** Shows a host name, and warns when it can pass for another one. */
export function HostName({ host }: { host: string }) {
  const { text, isInternational } = shownHost(host)
  const labels = text.split(".")
  const cut = labels.slice(0, -2).join(".").length
  return (
    <span className="flex min-w-0 items-center gap-1">
      {isInternational && (
        <WarningIcon
          role="img"
          aria-label={t("traffic.international")}
          className="size-3 shrink-0 text-warning"
        />
      )}
      <KeepsEnd text={text} cut={cut} most={60} />
    </span>
  )
}

function Tags({ row }: { row: TrafficRow }) {
  const { color, tags } = row
  return (
    <span className="flex min-w-0 gap-1">
      {isMarkColor(color) && <Tag>{t(`marks.${color}`)}</Tag>}
      {tags.slice(0, 5).map((tag) => (
        <Tag key={tag}>
          <UntrustedText text={tag} limit={60} />
        </Tag>
      ))}
    </span>
  )
}

const plain = (text: string | null, limit = 200) =>
  text === null ? null : (
    <UntrustedText text={text} limit={limit} hasTitle className="truncate" />
  )

const count = (value: number | null, format: (value: number) => string) =>
  value === null ? null : format(value)

const CELLS: Readonly<
  Record<BuiltInColumn, (row: TrafficRow) => React.ReactNode>
> = {
  number: ({ context }) => (
    <span className="text-muted-foreground">
      {count(context.number, String)}
    </span>
  ),
  time: ({ started }) => formatTime(started),
  method: ({ traffic }) => <Method method={traffic.untrusted_content.method} />,
  host: ({ traffic }) => {
    const { host } = traffic.untrusted_content
    return host === null ? null : <HostName host={host} />
  },
  path: ({ traffic }) => {
    const { path, query } = traffic.untrusted_content
    const text = query === null ? path : `${path}?${query}`
    return <KeepsEnd text={text} cut={path.lastIndexOf("/")} most={12} />
  },
  status: ({ status }) => status !== null && <Status status={status} />,
  type: ({ traffic }) => {
    const type = traffic.untrusted_content.response_type
    const name = type?.split(";", 1)[0]?.trim() ?? null
    // Most types start with the same word, which would hide the part that differs.
    return plain(name?.replace(/^application\/(?=.)/i, "") ?? null)
  },
  size: (row) => count(row.response_size, formatSize),
  duration: (row) => count(row.duration_ms, formatDuration),
  identity: ({ context }) => plain(context.identity),
  source: ({ context }) => plain(context.source),
  tags: (row) => <Tags row={row} />,
  title: ({ traffic }) => plain(traffic.untrusted_content.title),
  redirect: ({ traffic }) => plain(traffic.untrusted_content.redirect, 500),
  port: ({ port }) => port,
  requestSize: (row) => formatSize(row.request_size),
  requestType: ({ traffic }) => plain(traffic.untrusted_content.request_type),
  comments: ({ notes }) => (notes === 0 ? null : formatCount(notes)),
  credentials: (row) => row.has_credentials && t("traffic.credentials"),
}

/**
 * Draws one cell of the traffic table.
 *
 * @param headerValue Value of a custom column, which is loaded apart from the row.
 */
export function trafficCell(
  row: TrafficRow,
  column: string,
  headerValue: string | null
): React.ReactNode {
  return isBuiltIn(column) ? CELLS[column](row) : plain(headerValue, 500)
}
