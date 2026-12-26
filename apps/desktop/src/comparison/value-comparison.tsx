import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useVirtualRows } from "@rawbyte/ui/hooks/use-virtual-rows"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { d } from "@/messages/decoder"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { textOf } from "@/traffic/format/bytes"
import { runInSlices } from "@/traffic/format/slices"
import { formatCount, formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"
import { useLoaded } from "@/traffic/use-loaded"

import {
  type ByteComparison,
  compareBytes,
  COMPARED_BYTES,
  firstDifference,
  nextDifference,
} from "./bytes"
import {
  changedPart,
  compareLines,
  lineAt,
  type LineComparison,
  type LineParts,
  type LineRow,
  MAX_LINES,
} from "./lines"
import {
  compareStructure,
  type StructureComparison,
  structureKind,
} from "./structure"

const VIEWS = ["lines", "bytes", "structure"] as const
type View = (typeof VIEWS)[number]

const ROW_HEIGHT = 20
const BYTES_PER_ROW = 8
/** Equal bytes that are shown before and after the changed part of a line. */
const REACH = 60
/** Longest part of a line that is shown, in UTF-16 units. */
const SHOWN = 1_000

/** A value to compare. Its name is ready to display. */
export type ComparedValue = {
  name: string
  /** Reads the start of the value. */
  read: (
    length: number,
    signal: AbortSignal
  ) => Promise<{ bytes: Uint8Array; hasMore: boolean }>
}

/** Places of a structure that a comparison leaves out, such as `/time`. */
export type Ignoring = {
  paths: ReadonlySet<string>
  onIgnore: (path: string) => void
}

type Pair = readonly [Uint8Array, Uint8Array]

type Result =
  | { view: "lines"; comparison: LineComparison }
  | { view: "bytes"; comparison: ByteComparison }
  | { view: "structure"; comparison: StructureComparison | null }

async function compare(
  view: View,
  [first, second]: Pair,
  signal: AbortSignal
): Promise<Result> {
  if (view === "lines") {
    const comparison = await runInSlices(compareLines(first, second), signal)
    return { view, comparison }
  }
  if (view === "bytes") {
    const comparison = await runInSlices(compareBytes(first, second), signal)
    return { view, comparison }
  }
  const kind = structureKind(first)
  if (kind === null || kind !== structureKind(second)) {
    return { view, comparison: null }
  }
  return {
    view,
    comparison: await runInSlices(
      compareStructure(kind, first, second),
      signal
    ),
  }
}

/**
 * Compares two values as text, as bytes or by their structure.
 *
 * @param props.id Names the two values. Another name reads them again.
 * @param props.ignoring Places of the structure that are left out, and the way to leave out more.
 */
export function ValueComparison({
  id,
  first,
  second,
  ignoring,
}: {
  id: string
  first: ComparedValue
  second: ComparedValue
  ignoring?: Ignoring | undefined
}) {
  const panelId = React.useId()
  const [view, setView] = React.useState<View>("lines")
  const loaded = useLoaded(id, async (signal) => {
    const [left, right] = await Promise.all([
      first.read(COMPARED_BYTES, signal),
      second.read(COMPARED_BYTES, signal),
    ])
    const pair: Pair = [left.bytes, right.bytes]
    return {
      pair,
      isPartial: left.hasMore || right.hasMore,
      isEqual: firstDifference(...pair) === null,
    }
  })
  const values = loaded.value
  const result = useLoaded(
    values && !values.isEqual ? `${id} ${view}` : null,
    async (signal) => {
      if (!values) throw new Error("There is nothing to compare.")
      return compare(view, values.pair, signal)
    }
  )
  const error = loaded.error ?? result.error
  const names = [first.name, second.name] as const

  return (
    <div className="flex size-full min-h-0 flex-col">
      <Tabs
        value={view}
        onValueChange={(value) => {
          const next = VIEWS.find((known) => known === value)
          if (next) setView(next)
        }}
        className="h-8 shrink-0 border-b px-1"
      >
        <TabsList
          variant="line"
          aria-label={d("compare.views")}
          className="h-full!"
        >
          {VIEWS.map((known) => (
            <TabsTrigger key={known} value={known} aria-controls={panelId}>
              {d(`compare.${known}`)}
            </TabsTrigger>
          ))}
        </TabsList>
      </Tabs>
      {values?.isPartial && (
        <Notice isWarning>
          {d("compare.partial", { size: formatSize(COMPARED_BYTES) })}
        </Notice>
      )}
      <div
        id={panelId}
        role="tabpanel"
        aria-label={d(`compare.${view}`)}
        className="min-h-0 flex-1"
      >
        {error !== null ? (
          <ErrorState
            title={d("compare.failed")}
            reason={error}
            code="compare"
            isDataSafe
            onRetry={loaded.error === null ? result.retry : loaded.retry}
          />
        ) : values?.isEqual ? (
          <p role="status" className="p-2">
            {d(values.isPartial ? "compare.equalPart" : "compare.equal")}
          </p>
        ) : values && result.value ? (
          <Comparison
            key={`${id} ${view}`}
            result={result.value}
            pair={values.pair}
            names={names}
            ignoring={ignoring}
          />
        ) : (
          <LoadingState name={d("compare.loading")} />
        )}
      </div>
    </div>
  )
}

function Comparison({
  result,
  pair,
  names,
  ignoring,
}: {
  result: Result
  pair: Pair
  names: readonly [string, string]
  ignoring: Ignoring | undefined
}) {
  if (result.view === "lines") return <LineView {...result} />
  if (result.view === "bytes") {
    return <ByteView {...result} pair={pair} names={names} />
  }
  return <StructureView {...result} names={names} ignoring={ignoring} />
}

// -----------------------------------------------------------------------------
// Text
// -----------------------------------------------------------------------------

function LineView({ comparison }: { comparison: LineComparison }) {
  const { rows, left, right, added, removed, isRough } = comparison
  const [ref, shown] = useVirtualRows({
    count: rows.length,
    rowHeight: ROW_HEIGHT,
  })
  const digits = String(
    Math.max(left.starts.length, right.starts.length)
  ).length
  return (
    <div className="flex size-full min-h-0 flex-col">
      <p role="status" className="shrink-0 border-b px-2 py-1 text-2xs/4">
        {d("compare.lineCount", {
          removed: formatCount(removed),
          added: formatCount(added),
        })}
      </p>
      {isRough && <Notice>{d("compare.rough")}</Notice>}
      {(left.isCut || right.isCut) && (
        <Notice isWarning>
          {d("compare.linesCut", { count: formatCount(MAX_LINES) })}
        </Notice>
      )}
      <div
        ref={ref}
        role="table"
        aria-label={d("compare.table")}
        aria-rowcount={rows.length}
        tabIndex={0}
        dir="ltr"
        className="relative min-h-0 flex-1 overflow-auto overscroll-contain text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onScroll={shown.onScroll}
      >
        <div
          role="rowgroup"
          className="relative w-max min-w-full"
          style={{ height: shown.height }}
        >
          {rows.slice(shown.first, shown.end).map((row, offset) => {
            const index = shown.first + offset
            return (
              <div
                key={index}
                role="row"
                aria-rowindex={index + 1}
                data-kind={row.kind}
                className={cn(
                  // A row in the flow would make the list as wide as its longest line.
                  "absolute flex h-5 min-w-full gap-2 px-2 whitespace-pre",
                  row.kind === "removed" && "bg-destructive/10",
                  row.kind === "added" && "bg-success/10",
                  row.kind === "gap" && "bg-card text-muted-foreground"
                )}
                style={{ top: shown.topOf(index) }}
              >
                <LineCells row={row} comparison={comparison} digits={digits} />
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}

const SIGNS = { same: " ", removed: "-", added: "+" } as const

function LineCells({
  row,
  comparison,
  digits,
}: {
  row: LineRow
  comparison: LineComparison
  digits: number
}) {
  if (row.kind === "gap") {
    return (
      <span role="cell">
        {d("compare.gap", { count: formatCount(row.count) })}
      </span>
    )
  }
  const { left, right } = comparison
  const [place, partner] =
    row.kind === "added"
      ? [
          lineAt(right, row.right),
          row.partner === null ? null : lineAt(left, row.partner),
        ]
      : [
          lineAt(left, row.left),
          row.kind === "same" || row.partner === null
            ? null
            : lineAt(right, row.partner),
        ]
  const numbers = [
    "left" in row ? row.left : null,
    "right" in row ? row.right : null,
  ]
  return (
    <>
      <span role="cell" className="text-muted-foreground tabular-nums">
        {numbers
          .map((number) =>
            (number === null ? "" : String(number + 1)).padStart(digits)
          )
          .join(" ")}
      </span>
      <span
        role="cell"
        aria-label={
          row.kind === "same"
            ? undefined
            : d(
                row.kind === "added" ? "compare.addedRow" : "compare.removedRow"
              )
        }
        className={cn(
          row.kind === "removed" && "text-destructive",
          row.kind === "added" && "text-success"
        )}
      >
        {SIGNS[row.kind]}
      </span>
      <span role="cell">
        {partner === null ? (
          <UntrustedText text={shownText(place)} limit={SHOWN} />
        ) : (
          <Changed parts={changedPart(place, partner, REACH)} />
        )}
      </span>
    </>
  )
}

/** Reads the start of a line. Four bytes are the most that one shown character takes. */
const shownText = (line: Uint8Array) => textOf(line.subarray(0, SHOWN * 4))

function Changed({ parts }: { parts: LineParts }) {
  const { before, changed, after, isCutBefore, isCutAfter } = parts
  return (
    <>
      {isCutBefore && "\u2026"}
      <UntrustedText text={textOf(before)} />
      <span className="underline decoration-2 underline-offset-2">
        <UntrustedText text={shownText(changed)} limit={SHOWN} />
      </span>
      <UntrustedText text={textOf(after)} />
      {isCutAfter && "\u2026"}
    </>
  )
}

// -----------------------------------------------------------------------------
// Bytes
// -----------------------------------------------------------------------------

function ByteView({
  comparison,
  pair,
  names,
}: {
  comparison: ByteComparison
  pair: Pair
  names: readonly [string, string]
}) {
  const [first, second] = pair
  const count = Math.ceil(Math.max(first.length, second.length) / BYTES_PER_ROW)
  const [ref, shown] = useVirtualRows({ count, rowHeight: ROW_HEIGHT })
  const [current, setCurrent] = React.useState(comparison.first ?? 0)
  const goTo = (place: number) => {
    setCurrent(place)
    shown.scrollTo(Math.floor(place / BYTES_PER_ROW), "center")
  }
  const showFirst = React.useEffectEvent(() =>
    shown.scrollTo(
      Math.floor((comparison.first ?? 0) / BYTES_PER_ROW),
      "center"
    )
  )
  React.useEffect(() => showFirst(), [comparison])

  const indexes = Array.from(
    { length: Math.max(0, Math.min(count, shown.end) - shown.first) },
    (_, offset) => shown.first + offset
  )
  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b px-2 py-1">
        <p role="status" className="min-w-0 flex-1 basis-60 text-2xs/4">
          {d("compare.byteCount", {
            count: formatCount(comparison.count),
            offset: formatCount(comparison.first ?? 0),
            first: formatSize(first.length),
            second: formatSize(second.length),
          })}
        </p>
        <Button
          variant="outline"
          size="xs"
          onClick={() => goTo(comparison.first ?? 0)}
        >
          {d("compare.toFirst")}
        </Button>
        <Button
          variant="outline"
          size="xs"
          onClick={() => {
            // A run of changed bytes is one difference for a reader.
            let place = current
            while (
              place < Math.max(first.length, second.length) &&
              first[place] !== second[place]
            ) {
              place += 1
            }
            goTo(nextDifference(first, second, place) ?? comparison.first ?? 0)
          }}
        >
          {d("compare.next")}
        </Button>
      </div>
      {first.length !== second.length && (
        <Notice>{d("compare.sameOffset")}</Notice>
      )}
      <div
        ref={ref}
        role="table"
        aria-label={d("compare.byteTable")}
        aria-rowcount={count}
        tabIndex={0}
        dir="ltr"
        className="relative min-h-0 flex-1 overflow-auto overscroll-contain text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onScroll={shown.onScroll}
      >
        <div
          role="rowgroup"
          className="relative w-max min-w-full"
          style={{ height: shown.height }}
        >
          {indexes.map((index) => {
            const start = index * BYTES_PER_ROW
            return (
              <div
                key={index}
                role="row"
                aria-rowindex={index + 1}
                className="absolute flex h-5 min-w-full gap-4 px-2 whitespace-pre"
                style={{ top: shown.topOf(index) }}
              >
                <span role="cell" className="text-muted-foreground">
                  {start.toString(16).toUpperCase().padStart(8, "0")}
                </span>
                {pair.map((bytes, side) => (
                  <HexCell
                    key={side}
                    label={names[side] ?? ""}
                    bytes={bytes}
                    other={pair[side === 0 ? 1 : 0]}
                    start={start}
                    current={current}
                  />
                ))}
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}

function HexCell({
  label,
  bytes,
  other,
  start,
  current,
}: {
  label: string
  bytes: Uint8Array
  other: Uint8Array
  start: number
  current: number
}) {
  const places = Array.from(
    { length: BYTES_PER_ROW },
    (_, offset) => start + offset
  )
  return (
    <span role="cell" title={label}>
      {places
        .map((place) => {
          const byte = bytes[place]
          return (
            <span
              key={place}
              data-changed={byte === other[place] ? undefined : ""}
              className={cn(
                byte !== other[place] &&
                  "bg-muted text-warning underline underline-offset-2",
                place === current && "outline outline-ring"
              )}
            >
              {byte === undefined ? "  " : byte.toString(16).padStart(2, "0")}
            </span>
          )
        })
        .flatMap((cell, index) => (index === 0 ? [cell] : [" ", cell]))}
      {"  "}
      <span className="text-muted-foreground">
        {places
          .map((place) => {
            const byte = bytes[place]
            if (byte === undefined) return " "
            return byte >= 0x20 && byte < 0x7f ? String.fromCharCode(byte) : "."
          })
          .join("")}
      </span>
    </span>
  )
}

// -----------------------------------------------------------------------------
// Structure
// -----------------------------------------------------------------------------

function StructureView({
  comparison,
  names,
  ignoring,
}: {
  comparison: StructureComparison | null
  names: readonly [string, string]
  ignoring: Ignoring | undefined
}) {
  if (comparison === null) {
    return (
      <EmptyState
        title={d("compare.structureNoneTitle")}
        description={d("compare.structureNone")}
      />
    )
  }
  if ("problem" in comparison) {
    return (
      <EmptyState
        title={d("compare.structureNoneTitle")}
        description={d(
          comparison.problem === "broken"
            ? "compare.structureBroken"
            : "compare.structureLarge",
          { name: names[comparison.side] }
        )}
      />
    )
  }
  const { hasMore } = comparison
  const differences = comparison.differences.filter(
    ({ path }) => !ignoring?.paths.has(path)
  )
  if (differences.length === 0) {
    return (
      <p role="status" className="p-2">
        {d(
          comparison.differences.length === 0
            ? "compare.structureSame"
            : "compare.structureIgnored"
        )}
      </p>
    )
  }
  return (
    <div
      role="region"
      aria-label={d("compare.structureTable")}
      tabIndex={0}
      className="size-full overflow-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
    >
      <table className="w-full min-w-120 table-fixed text-left">
        <thead>
          <tr className="border-b text-2xs text-muted-foreground">
            {[d("compare.place"), ...names].map((name, index) => (
              <th key={index} scope="col" className="px-2 py-1 font-medium">
                {name}
              </th>
            ))}
            {ignoring && (
              <th className="w-24">
                <span className="sr-only">{d("compare.actions")}</span>
              </th>
            )}
          </tr>
        </thead>
        <tbody>
          {differences.map(({ path, values }) => (
            <tr
              key={path}
              className="border-b align-top [contain-intrinsic-size:auto_1.75rem] [content-visibility:auto] last:border-b-0"
            >
              <th scope="row" className="px-2 py-1 font-normal wrap-anywhere">
                {path === "" ? (
                  d("compare.whole")
                ) : (
                  <UntrustedText text={path} limit={500} />
                )}
              </th>
              {values.map((value, side) => (
                <td key={side} className="px-2 py-1 wrap-anywhere">
                  {value === null ? (
                    <span className="text-muted-foreground">
                      {d("compare.missing")}
                    </span>
                  ) : (
                    <UntrustedText text={value} limit={500} />
                  )}
                </td>
              ))}
              {ignoring && (
                <td className="px-1 text-right">
                  <Button
                    variant="ghost"
                    size="xs"
                    aria-label={d("compare.ignorePlace", {
                      path: inert(path, 100),
                    })}
                    onClick={() => ignoring.onIgnore(path)}
                  >
                    {d("compare.ignore")}
                  </Button>
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
      {hasMore && (
        <p className="p-2 text-warning">
          {d("compare.structureMore", {
            count: formatCount(differences.length),
          })}
        </p>
      )}
    </div>
  )
}
