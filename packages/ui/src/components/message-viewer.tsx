/**
 * Shows the exact bytes of a message as text or as hex.
 *
 * Responsibilities: draw only the rows on screen, mark matches and the selection, and give the
 * selected bytes back unchanged. The selection is a range of bytes and not of page text, so it
 * survives scrolling and never contains the labels of invisible characters.
 */
import * as React from "react"
import { cn } from "cn"

import { useVirtualRows } from "@rawbyte/ui/hooks/use-virtual-rows"
import {
  hexRuns,
  layoutRows,
  type MessageText,
  rowAt,
  type RowLayout,
  type Run,
  runsOf,
  styleRuns,
  type StyledRange,
} from "@rawbyte/ui/lib/message-lines"
import { stylesOf, type Syntax } from "@rawbyte/ui/lib/message-syntax"

/** Matches the line height of `text-xs/5`. */
const ROW_HEIGHT = 20
/** Longest row without wrapping. Longer lines continue on the next row. */
const UNWRAPPED_COLUMNS = 1_024
/** How far back to look for the start of a line that began above the window. */
const LINE_SEARCH = 8_192

/** One place to mark, in bytes from the start of the whole message. */
export type Mark = { offset: number; length: number }

type Selection = { anchor: number; focus: number }

type MessageViewerProps = {
  label: string
  /** The loaded bytes. Keep the object stable, because a new one is laid out again. */
  message: MessageText
  /** Place of the first loaded byte in the whole message. */
  base?: number
  mode?: "text" | "hex"
  syntax?: Syntax
  /** Breaks long lines at the edge of the pane. */
  isWrapped?: boolean
  /** Gives labels to spaces, line ends and look-alike letters too. */
  showHidden?: boolean
  /** Places to mark, in order. */
  matches?: readonly Mark[]
  /** Index of the match to scroll to and to stand out. */
  currentMatch?: number | null
  /** Receives the exact selected bytes when the person copies. */
  onCopy?: (bytes: Uint8Array) => void
  /**
   * Receives a way to read the exact selected bytes and their place, counted from the start of the
   * message. Both are null when nothing is selected.
   */
  onSelect?: (
    read: (() => Uint8Array) | null,
    place: { offset: number; length: number } | null
  ) => void
}

const NO_MARKS: readonly Mark[] = []

/** Draws a message, or the loaded part of a large one. */
export function MessageViewer({
  label,
  message,
  base = 0,
  mode = "text",
  syntax = "plain",
  isWrapped = true,
  showHidden = false,
  matches = NO_MARKS,
  currentMatch = null,
  onCopy,
  onSelect,
}: MessageViewerProps) {
  const rulerRef = React.useRef<HTMLSpanElement>(null)
  const [charWidth, setCharWidth] = React.useState(7.2)
  const [selection, setSelection] = React.useState<Selection | null>(null)
  const [width, setWidth] = React.useState<number | null>(null)
  const isHex = mode === "hex"
  const size = message.bytes.length

  const gutter = isHex ? 9 : 7
  const room = width === null ? 80 : Math.floor(width / charWidth) - gutter - 2
  const columns = isWrapped ? room : UNWRAPPED_COLUMNS
  const bytesPerRow = room >= 66 ? 16 : 8
  const layout = React.useMemo(
    () => (isHex ? null : layoutRows(message, columns, showHidden)),
    [isHex, message, columns, showHidden]
  )
  const count = layout?.count ?? Math.max(1, Math.ceil(size / bytesPerRow))
  const [ref, rows] = useVirtualRows({ count, rowHeight: ROW_HEIGHT })

  React.useLayoutEffect(() => {
    const element = ref.current
    const ruler = rulerRef.current
    if (!element || !ruler) return
    const observer = new ResizeObserver(() => {
      setWidth(element.clientWidth)
      setCharWidth(ruler.getBoundingClientRect().width / 100)
    })
    observer.observe(element)
    observer.observe(ruler)
    return () => observer.disconnect()
  }, [ref])

  const rowOf = (offset: number) =>
    layout ? rowAt(layout, offset) : Math.floor(offset / bytesPerRow)
  const boundsOf = (row: number): [start: number, end: number] =>
    layout
      ? [layout.starts[row] ?? size, layout.starts[row + 1] ?? size]
      : [
          Math.min(size, row * bytesPerRow),
          Math.min(size, (row + 1) * bytesPerRow),
        ]

  const showMatch = React.useEffectEvent(() => {
    const match = currentMatch === null ? undefined : matches[currentMatch]
    if (!match || match.offset < base || match.offset >= base + size) return
    rows.scrollTo(rowOf(match.offset - base), "center")
  })
  React.useEffect(
    () => showMatch(),
    [currentMatch, matches, base, message, layout]
  )

  const from = selection ? Math.min(selection.anchor, selection.focus) : 0
  const to = selection ? Math.max(selection.anchor, selection.focus) : 0

  const tellSelection = React.useEffectEvent((isGone: boolean) => {
    if (isGone || from === to) onSelect?.(null, null)
    else {
      onSelect?.(() => message.bytes.slice(from, to), {
        offset: base + from,
        length: to - from,
      })
    }
  })
  React.useEffect(() => tellSelection(false), [message, from, to])
  React.useEffect(() => () => tellSelection(true), [])

  const offsetAt = (x: number, y: number): number | null => {
    const element = ref.current
    if (!element) return null
    const box = element.getBoundingClientRect()
    const inside = Math.min(box.bottom - 2, Math.max(box.top + 1, y))
    for (const row of element.querySelectorAll<HTMLElement>("[data-row]")) {
      const { top, bottom } = row.getBoundingClientRect()
      if (inside < top || inside >= bottom) continue
      const index = Number(row.dataset.row)
      if (y < box.top || y > box.bottom) {
        rows.scrollTo(
          Math.min(count - 1, Math.max(0, index + (y < box.top ? -1 : 1)))
        )
      }
      return offsetInRow(row, x) ?? boundsOf(index)[1]
    }
    return null
  }

  const extendByRow = (step: number) => {
    const { anchor, focus } = selection ?? { anchor: 0, focus: 0 }
    const row = rowOf(focus) + step
    const next = row < 0 ? 0 : row >= count ? size : boundsOf(row)[0]
    setSelection({ anchor, focus: next })
    rows.scrollTo(Math.min(count - 1, Math.max(0, row)))
  }

  const onKeyDown = (event: React.KeyboardEvent) => {
    const isMod = event.ctrlKey || event.metaKey
    if (isMod && event.key.toLowerCase() === "a") {
      setSelection({ anchor: 0, focus: size })
    } else if (event.shiftKey && !isMod && event.key === "ArrowDown") {
      extendByRow(1)
    } else if (event.shiftKey && !isMod && event.key === "ArrowUp") {
      extendByRow(-1)
    } else if (event.key === "Escape" && selection) setSelection(null)
    else return
    event.preventDefault()
  }

  const indexes: number[] = []
  const last = Math.min(rows.end, count)
  for (let index = rows.first; index < last; index += 1) indexes.push(index)

  return (
    <div
      ref={ref}
      role="region"
      aria-label={label}
      tabIndex={0}
      data-slot="message-viewer"
      data-mode={mode}
      dir="ltr"
      className="relative size-full cursor-text overflow-auto overscroll-contain text-xs/5 outline-none select-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      onScroll={rows.onScroll}
      onKeyDown={onKeyDown}
      onCopy={(event) => {
        if (from === to) return
        event.preventDefault()
        onCopy?.(message.bytes.slice(from, to))
      }}
      onMouseDown={(event) => {
        // The browser would start its own selection, which ends where the drawn rows end.
        if (event.button !== 0 || isOnScrollbar(event)) return
        event.preventDefault()
        event.currentTarget.focus({ preventScroll: true })
      }}
      onPointerDown={(event) => {
        if (event.button !== 0 || isOnScrollbar(event)) return
        const offset = offsetAt(event.clientX, event.clientY)
        if (offset === null) return
        event.currentTarget.setPointerCapture(event.pointerId)
        setSelection((old) => ({
          anchor: event.shiftKey && old ? old.anchor : offset,
          focus: offset,
        }))
      }}
      onPointerMove={(event) => {
        if (!event.currentTarget.hasPointerCapture(event.pointerId)) return
        const offset = offsetAt(event.clientX, event.clientY)
        if (offset === null) return
        setSelection((old) => old && { ...old, focus: offset })
      }}
      onDoubleClick={(event) => {
        const offset = offsetAt(event.clientX, event.clientY)
        if (offset !== null) setSelection(wordAt(message.bytes, offset))
      }}
    >
      <span
        ref={rulerRef}
        aria-hidden="true"
        className="invisible absolute whitespace-pre"
      >
        {"0".repeat(100)}
      </span>
      <div
        className={cn("relative", !isWrapped && !isHex && "w-max min-w-full")}
        style={{
          height: rows.height,
          minWidth:
            isWrapped || isHex
              ? undefined
              : `${longestRow(layout) + gutter + 2}ch`,
        }}
      >
        {indexes.map((index) => {
          const [start, end] = boundsOf(index)
          const line = layout?.lines[index] ?? 0
          const isContinued =
            layout !== null && index > 0 && layout.lines[index - 1] === line
          return (
            <ViewerRow
              key={index}
              index={index}
              top={rows.topOf(index)}
              start={start}
              end={end}
              gutter={
                isHex
                  ? (base + start).toString(16).toUpperCase().padStart(8, "0")
                  : isContinued
                    ? ""
                    : String(line)
              }
              gutterWidth={gutter}
              message={message}
              base={base}
              isHex={isHex}
              hexColumns={bytesPerRow}
              syntax={syntax}
              showHidden={showHidden}
              matches={matches}
              currentMatch={currentMatch}
              selectedFrom={Math.max(start, from)}
              selectedTo={Math.min(end, to)}
            />
          )
        })}
      </div>
    </div>
  )
}

function isOnScrollbar(event: React.MouseEvent<HTMLElement>): boolean {
  const { left, top } = event.currentTarget.getBoundingClientRect()
  const { clientWidth, clientHeight } = event.currentTarget
  return (
    event.clientX - left >= clientWidth || event.clientY - top >= clientHeight
  )
}

/** A bound for the widest row. Every byte can take up to eight columns, but rows are limited. */
function longestRow(layout: RowLayout | null): number {
  if (!layout) return 0
  let longest = 0
  for (let row = 0; row < layout.count; row += 1) {
    const length = (layout.starts[row + 1] ?? 0) - (layout.starts[row] ?? 0)
    if (length > longest) longest = length
  }
  return Math.min(UNWRAPPED_COLUMNS, longest)
}

/** Finds the byte before which the pointer is, or null when it is after the end of the row. */
function offsetInRow(row: HTMLElement, x: number): number | null {
  for (const run of row.querySelectorAll<HTMLElement>("[data-offset]")) {
    const { right } = run.getBoundingClientRect()
    if (x >= right) continue
    const offset = Number(run.dataset.offset)
    const unitBytes = Number(run.dataset.unitBytes)
    const unitChars = Number(run.dataset.unitChars)
    const text = run.firstChild
    if (!(text instanceof Text) || text.length === unitChars) return offset
    const range = document.createRange()
    let low = 0
    let high = Math.floor(text.length / unitChars)
    while (low < high) {
      const middle = (low + high) >> 1
      range.setStart(text, middle * unitChars)
      range.setEnd(text, (middle + 1) * unitChars)
      const box = range.getBoundingClientRect()
      if (box.left + box.width / 2 <= x) low = middle + 1
      else high = middle
    }
    return offset + low * unitBytes
  }
  return null
}

const isWordByte = (byte: number) =>
  byte >= 0x80 ||
  (byte >= 0x30 && byte <= 0x39) ||
  (byte >= 0x41 && byte <= 0x5a) ||
  (byte >= 0x61 && byte <= 0x7a) ||
  byte === 0x5f ||
  byte === 0x2d

function wordAt(bytes: Uint8Array, offset: number): Selection {
  // A value of 10 MB is one word, and nobody means all of it with a double click.
  const reach = 4_096
  let anchor = offset
  let focus = offset
  while (
    anchor > 0 &&
    offset - anchor < reach &&
    isWordByte(bytes[anchor - 1] ?? 0)
  ) {
    anchor -= 1
  }
  while (
    focus < bytes.length &&
    focus - offset < reach &&
    isWordByte(bytes[focus] ?? 0)
  ) {
    focus += 1
  }
  return { anchor, focus }
}

type ViewerRowProps = {
  index: number
  top: number
  start: number
  end: number
  gutter: string
  gutterWidth: number
  message: MessageText
  base: number
  isHex: boolean
  hexColumns: number
  syntax: Syntax
  showHidden: boolean
  matches: readonly Mark[]
  currentMatch: number | null
  selectedFrom: number
  selectedTo: number
}

const ViewerRow = React.memo(function ViewerRow({
  index,
  top,
  start,
  end,
  gutter,
  gutterWidth,
  message,
  base,
  isHex,
  hexColumns,
  syntax,
  showHidden,
  matches,
  currentMatch,
  selectedFrom,
  selectedTo,
}: ViewerRowProps) {
  const marks = [
    ...matchStyles(matches, currentMatch, base + start, base + end, base),
    ...(selectedFrom < selectedTo
      ? [
          {
            start: selectedFrom,
            end: selectedTo,
            style: "bg-foreground text-background",
          },
        ]
      : []),
  ]
  return (
    <div
      data-row={index}
      className="absolute inset-x-0 flex h-5 overflow-y-clip whitespace-pre"
      style={{ top }}
    >
      <span
        aria-hidden="true"
        className="shrink-0 pr-[2ch] text-right text-muted-foreground"
        style={{ width: `${gutterWidth + 2}ch` }}
      >
        {gutter}
      </span>
      {isHex ? (
        <HexCells
          {...hexRuns(message.bytes, start, end)}
          columns={hexColumns}
          marks={marks}
        />
      ) : (
        <span className="[unicode-bidi:isolate-override]">
          <Runs
            runs={runsOf(message, start, end, showHidden)}
            ranges={[...syntaxStyles(message, start, end, syntax), ...marks]}
          />
        </span>
      )}
    </div>
  )
})

function HexCells({
  numbers,
  ascii,
  columns,
  marks,
}: {
  numbers: Run
  ascii: Run
  columns: number
  marks: readonly StyledRange[]
}) {
  return (
    <>
      <span className="shrink-0" style={{ width: `${columns * 3 + 1}ch` }}>
        <Runs runs={[numbers]} ranges={marks} />
      </span>
      <span className="text-muted-foreground">
        <Runs runs={[ascii]} ranges={marks} />
      </span>
    </>
  )
}

function Runs({
  runs,
  ranges,
}: {
  runs: readonly Run[]
  ranges: readonly StyledRange[]
}) {
  return styleRuns(runs, ranges).map((run) => (
    <span
      key={run.offset}
      data-offset={run.offset}
      data-unit-bytes={run.unitBytes}
      data-unit-chars={run.unitChars}
      data-mark={run.isMark ? "" : undefined}
      className={cn(run.isMark && "bg-muted text-warning", ...run.styles)}
    >
      {run.text}
    </span>
  ))
}

function matchStyles(
  matches: readonly Mark[],
  current: number | null,
  start: number,
  end: number,
  base: number
): StyledRange[] {
  let low = 0
  let high = matches.length
  while (low < high) {
    const middle = (low + high) >> 1
    const match = matches[middle]
    if (match && match.offset + match.length <= start) low = middle + 1
    else high = middle
  }
  const found: StyledRange[] = []
  for (let index = low; index < matches.length; index += 1) {
    const match = matches[index]
    if (!match || match.offset >= end) break
    found.push({
      start: match.offset - base,
      end: match.offset + match.length - base,
      style:
        index === current
          ? "bg-primary text-primary-foreground"
          : "bg-warning text-warning-foreground",
    })
  }
  return found
}

function syntaxStyles(
  message: MessageText,
  start: number,
  end: number,
  syntax: Syntax
): StyledRange[] {
  const { bytes, headLength } = message
  const isHead = start < headLength
  if (!isHead && syntax === "plain") return []
  const searchFrom = Math.max(0, start - LINE_SEARCH)
  const before = bytes.subarray(searchFrom, start).lastIndexOf(0x0a)
  // A line that began further back stays without colors, because its state is unknown.
  if (before < 0 && searchFrom > 0) return []
  const lineStart = searchFrom + before + 1
  return stylesOf(bytes, lineStart, end, isHead, syntax)
}
