/**
 * A table that stays fast with a million rows.
 *
 * Responsibilities: draw only the rows on screen, keep header and rows aligned, resize and move
 * columns, and turn pointer and keyboard input into row numbers. It holds no data and no selection:
 * the caller owns both, so a selection can follow its items when rows arrive or the order changes.
 */
import * as React from "react"
import { CaretDownIcon, CaretUpIcon } from "@phosphor-icons/react"
import { cn } from "cn"

import { useVirtualRows } from "@rawbyte/ui/hooks/use-virtual-rows"
import {
  columnWidth,
  fitColumns,
  type TableColumn,
} from "@rawbyte/ui/lib/table-columns"

/** How a row was chosen. */
export type RowChoice = {
  /** Extends the selection from the last chosen row. */
  extend: boolean
  /** Adds the row, or takes it out, and keeps the others. */
  toggle: boolean
}

/** Moves the table from outside. */
export type VirtualTableHandle = {
  scrollTo: (index: number, align?: "nearest" | "center") => void
  focus: () => void
}

type VirtualTableProps<Row> = {
  ref?: React.Ref<VirtualTableHandle>
  label: string
  /** Explains the keys of the header to assistive technology. */
  headerHint: string
  columns: readonly TableColumn[]
  rowCount: number
  /** False while more rows may exist than are counted. */
  isCountExact?: boolean
  /** Row height in CSS pixels. It must match the `--row-height` token. */
  rowHeight: number
  /** Returns a row, or undefined while it is being loaded. */
  rowAt: (index: number) => Row | undefined
  renderCell: (row: Row, column: string) => React.ReactNode
  /** Classes for a whole row, such as quiet text. */
  rowClass?: (row: Row) => string | undefined
  isSelected: (row: Row) => boolean
  /** The row that the keyboard is on, or null. */
  activeIndex: number | null
  onChoose: (index: number, choice: RowChoice) => void
  onChooseAll?: () => void
  /** Runs on Enter and on a double click. */
  onOpen?: (index: number) => void
  sort?: { column: string; descending: boolean } | null
  onSort?: (column: string) => void
  onResize?: (column: string, width: number) => void
  /** Puts a column in the place of another one. */
  onMove?: (column: string, to: string) => void
  /** Hears which rows are drawn, so that they can be loaded. */
  onRange?: (first: number, end: number) => void
  /** Hears whether the first row is in view. */
  onTopChange?: (isAtTop: boolean) => void
}

const RESIZE_STEP = 16

/**
 * Draws the table.
 *
 * The table itself keeps the focus while the arrow keys move through the rows. The header is one more
 * stop: the arrow keys move between columns, Enter sorts, Shift with an arrow key resizes, and Alt
 * with an arrow key moves the column.
 */
export function VirtualTable<Row>({
  ref,
  label,
  headerHint,
  columns,
  rowCount,
  isCountExact = true,
  rowHeight,
  rowAt,
  renderCell,
  rowClass,
  isSelected,
  activeIndex,
  onChoose,
  onChooseAll,
  onOpen,
  sort = null,
  onSort,
  onResize,
  onMove,
  onRange,
  onTopChange,
}: VirtualTableProps<Row>) {
  const id = React.useId()
  const [gridRef, rows] = useVirtualRows({
    count: rowCount,
    rowHeight,
    headerHeight: rowHeight,
  })
  const { first, end, isAtTop } = rows
  const shown = fitColumns(columns, rows.width)
  const template = shown
    .map(({ width, grows }) =>
      grows === true ? `minmax(${width}px, 1fr)` : `${width}px`
    )
    .join(" ")
  const minWidth = shown.reduce((sum, { width }) => sum + width, 0)

  React.useImperativeHandle(ref, () => ({
    scrollTo: rows.scrollTo,
    focus: () => gridRef.current?.focus({ preventScroll: true }),
  }))

  const reportRange = React.useEffectEvent(() => onRange?.(first, end))
  React.useEffect(() => reportRange(), [first, end, rowCount])
  const reportTop = React.useEffectEvent(() => onTopChange?.(isAtTop))
  React.useEffect(() => reportTop(), [isAtTop])

  const goTo = (index: number, choice: RowChoice) => {
    const next = Math.min(rowCount - 1, Math.max(0, index))
    if (next < 0) return
    rows.scrollTo(next)
    onChoose(next, choice)
  }

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.target !== event.currentTarget) return
    const isMod = event.ctrlKey || event.metaKey
    if (event.altKey) return
    const from = activeIndex ?? first - 1
    const steps: Readonly<Record<string, number>> = {
      ArrowDown: from + 1,
      ArrowUp: from - 1,
      PageDown: from + rows.pageRows(),
      PageUp: from - rows.pageRows(),
      Home: 0,
      End: rowCount - 1,
    }
    const target = Object.hasOwn(steps, event.key)
      ? steps[event.key]
      : undefined
    if (target !== undefined) {
      if (isMod && event.key.startsWith("Page")) return
      goTo(target, { extend: event.shiftKey, toggle: false })
    } else if (event.key === " " && activeIndex !== null) {
      onChoose(activeIndex, { extend: event.shiftKey, toggle: true })
    } else if (event.key === "Enter" && !isMod && activeIndex !== null) {
      onOpen?.(activeIndex)
    } else if (isMod && event.key.toLowerCase() === "a" && onChooseAll) {
      onChooseAll()
    } else return
    event.preventDefault()
  }

  const indexes: number[] = []
  const last = Math.min(end, rowCount)
  for (let index = first; index < last; index += 1) indexes.push(index)
  const isActiveDrawn =
    activeIndex !== null && activeIndex >= first && activeIndex < last

  return (
    <div
      ref={gridRef}
      role="grid"
      aria-label={label}
      aria-rowcount={isCountExact ? rowCount + 1 : -1}
      aria-colcount={shown.length}
      aria-multiselectable="true"
      aria-activedescendant={
        isActiveDrawn ? `${id}-${String(activeIndex)}` : undefined
      }
      tabIndex={0}
      data-slot="virtual-table"
      className="group/grid relative size-full overflow-auto overscroll-contain outline-none select-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      onScroll={rows.onScroll}
      onKeyDown={onKeyDown}
    >
      <div
        role="rowgroup"
        className="sticky top-0 z-10 border-b bg-background"
        style={{ minWidth, height: rowHeight }}
      >
        <TableHeader
          columns={shown}
          template={template}
          hint={headerHint}
          sort={sort}
          onSort={onSort}
          onResize={onResize}
          onMove={onMove}
        />
      </div>
      <div
        role="rowgroup"
        className="relative"
        style={{ minWidth, height: rows.height }}
      >
        {indexes.map((index) => {
          const row = rowAt(index)
          return (
            <TableRow
              key={index}
              id={`${id}-${index}`}
              index={index}
              top={rows.topOf(index)}
              height={rowHeight}
              row={row}
              columns={shown}
              template={template}
              isSelected={row !== undefined && isSelected(row)}
              isActive={index === activeIndex}
              className={row === undefined ? undefined : rowClass?.(row)}
              renderCell={renderCell}
              onChoose={onChoose}
              onOpen={onOpen}
            />
          )
        })}
      </div>
    </div>
  )
}

type TableRowProps<Row> = {
  id: string
  index: number
  top: number
  height: number
  row: Row | undefined
  columns: readonly TableColumn[]
  template: string
  isSelected: boolean
  isActive: boolean
  className: string | undefined
  renderCell: (row: Row, column: string) => React.ReactNode
  onChoose: (index: number, choice: RowChoice) => void
  onOpen: ((index: number) => void) | undefined
}

// PERF: Scrolling by one row draws one row. The handlers are compared too, so callers keep them
// stable.
const TableRow = React.memo(function TableRow<Row>({
  id,
  index,
  top,
  height,
  row,
  columns,
  template,
  isSelected,
  isActive,
  className,
  renderCell,
  onChoose,
  onOpen,
}: TableRowProps<Row>) {
  return (
    <div
      id={id}
      role="row"
      aria-rowindex={index + 2}
      aria-selected={isSelected}
      aria-busy={row === undefined || undefined}
      data-active={isActive || undefined}
      className={cn(
        "absolute inset-x-0 grid items-center border-b border-border/50 text-xs/5 hover:bg-muted/50 aria-selected:bg-accent aria-selected:text-accent-foreground data-active:outline data-active:-outline-offset-1 data-active:outline-ring",
        className
      )}
      style={{ top, height, gridTemplateColumns: template }}
      onClick={(event) =>
        onChoose(index, {
          extend: event.shiftKey,
          toggle: event.ctrlKey || event.metaKey,
        })
      }
      onDoubleClick={() => onOpen?.(index)}
      onContextMenu={() => {
        // The menu acts on what is selected, so a click outside the selection moves it first.
        if (!isSelected) onChoose(index, { extend: false, toggle: false })
      }}
    >
      {columns.map((column, place) => (
        <div
          key={column.id}
          role="gridcell"
          aria-colindex={place + 1}
          data-column={column.id}
          className={cn(
            "flex h-full min-w-0 items-center overflow-hidden px-2 whitespace-pre",
            column.isNumber && "justify-end tabular-nums"
          )}
        >
          {row === undefined ? (
            <span className="h-2 w-1/2 bg-muted" />
          ) : (
            renderCell(row, column.id)
          )}
        </div>
      ))}
    </div>
  )
}) as <Row>(props: TableRowProps<Row>) => React.ReactNode

const COLUMN_DATA = "application/x-rawbyte-column"

function TableHeader({
  columns,
  template,
  hint,
  sort,
  onSort,
  onResize,
  onMove,
}: {
  columns: readonly TableColumn[]
  template: string
  hint: string
  sort: { column: string; descending: boolean } | null
  onSort: ((column: string) => void) | undefined
  onResize: ((column: string, width: number) => void) | undefined
  onMove: ((column: string, to: string) => void) | undefined
}) {
  const hintId = React.useId()
  const rowRef = React.useRef<HTMLDivElement>(null)
  const [stop, setStop] = React.useState(0)
  const [dropTarget, setDropTarget] = React.useState<string | null>(null)
  const current = Math.min(stop, columns.length - 1)
  const movedColumn = React.useRef<string | null>(null)

  // The browser drops the focus when the element of the column moves in the page.
  React.useLayoutEffect(() => {
    const id = movedColumn.current
    if (id === null) return
    movedColumn.current = null
    const place = columns.findIndex((column) => column.id === id)
    const buttons = rowRef.current?.querySelectorAll<HTMLElement>(
      "[data-column-button]"
    )
    buttons?.[place]?.focus()
  }, [columns])

  const focusColumn = (place: number) => {
    const next = Math.min(columns.length - 1, Math.max(0, place))
    setStop(next)
    const buttons = rowRef.current?.querySelectorAll<HTMLElement>(
      "[data-column-button]"
    )
    buttons?.[next]?.focus()
  }

  const onKeyDown = (event: React.KeyboardEvent, place: number) => {
    const column = columns[place]
    const step =
      event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0
    if (!column || event.ctrlKey || event.metaKey) return
    if (step !== 0 && event.shiftKey) {
      onResize?.(column.id, columnWidth(column.width + step * RESIZE_STEP))
    } else if (step !== 0 && event.altKey) {
      const neighbor = columns[place + step]
      if (neighbor) {
        movedColumn.current = column.id
        onMove?.(column.id, neighbor.id)
      }
    } else if (step !== 0) focusColumn(place + step)
    else if (event.key === "Home") focusColumn(0)
    else if (event.key === "End") focusColumn(columns.length - 1)
    else return
    event.preventDefault()
  }

  return (
    <div
      ref={rowRef}
      role="row"
      aria-rowindex={1}
      className="grid h-full"
      style={{ gridTemplateColumns: template }}
    >
      {columns.map((column, place) => {
        const direction =
          sort?.column === column.id
            ? sort.descending
              ? "descending"
              : "ascending"
            : undefined
        const Arrow = direction === "ascending" ? CaretUpIcon : CaretDownIcon
        return (
          <div
            key={column.id}
            role="columnheader"
            aria-colindex={place + 1}
            aria-sort={column.isSortable ? (direction ?? "none") : undefined}
            data-column={column.id}
            className={cn(
              "relative flex min-w-0",
              dropTarget === column.id && "bg-accent"
            )}
            onDragOver={(event) => {
              if (!event.dataTransfer.types.includes(COLUMN_DATA)) return
              event.preventDefault()
              setDropTarget(column.id)
            }}
            onDragLeave={() => setDropTarget(null)}
            onDrop={(event) => {
              const moved = event.dataTransfer.getData(COLUMN_DATA)
              setDropTarget(null)
              if (moved === "") return
              event.preventDefault()
              onMove?.(moved, column.id)
            }}
          >
            <button
              type="button"
              data-column-button=""
              tabIndex={place === current ? 0 : -1}
              aria-describedby={hintId}
              draggable={onMove !== undefined}
              className={cn(
                "flex size-full min-w-0 items-center gap-1 px-2 text-2xs font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset",
                column.isNumber && "justify-end"
              )}
              onFocus={() => setStop(place)}
              onKeyDown={(event) => onKeyDown(event, place)}
              onClick={() => {
                if (column.isSortable) onSort?.(column.id)
              }}
              onDragStart={(event) => {
                event.dataTransfer.setData(COLUMN_DATA, column.id)
                event.dataTransfer.effectAllowed = "move"
              }}
            >
              <span className="truncate">{column.label}</span>
              {direction && <Arrow aria-hidden className="size-3 shrink-0" />}
            </button>
            {onResize && <ResizeHandle column={column} onResize={onResize} />}
          </div>
        )
      })}
      <span id={hintId} hidden>
        {hint}
      </span>
    </div>
  )
}

/** For the pointer only. The header button does the same from the keyboard. */
function ResizeHandle({
  column,
  onResize,
}: {
  column: TableColumn
  onResize: (column: string, width: number) => void
}) {
  const start = React.useRef<{ x: number; width: number } | null>(null)
  return (
    <span
      aria-hidden="true"
      data-resize={column.id}
      className="absolute inset-y-0 right-0 z-10 w-2 cursor-col-resize touch-none border-r border-border hover:border-ring"
      onPointerDown={(event) => {
        if (event.button !== 0) return
        event.preventDefault()
        event.currentTarget.setPointerCapture(event.pointerId)
        const header = event.currentTarget.parentElement
        start.current = {
          x: event.clientX,
          width: header?.offsetWidth ?? column.width,
        }
      }}
      onPointerMove={(event) => {
        if (!start.current) return
        const { x, width } = start.current
        onResize(column.id, columnWidth(width + event.clientX - x))
      }}
      onPointerUp={() => {
        start.current = null
      }}
      onPointerCancel={() => {
        start.current = null
      }}
    />
  )
}
