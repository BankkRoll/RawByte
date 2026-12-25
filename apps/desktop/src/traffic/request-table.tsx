import * as React from "react"
import {
  VirtualTable,
  type VirtualTableHandle,
} from "@rawbyte/ui/components/virtual-table"
import { moveColumn } from "@rawbyte/ui/lib/table-columns"
import { cn } from "cn"

import { t } from "@/messages"
import { useAppearance } from "@/settings/appearance-context"

import { trafficCell } from "./cells"
import { columnOfSort, sortFieldOf, tableColumns } from "./columns"
import { HeaderValues } from "./header-values"
import { isMarkColor, MARK_FILLS } from "./marks"
import type { TrafficRow } from "./source"
import type { Traffic } from "./traffic-context"
import type { ListState } from "./traffic-list"

/** Matches the `--row-height` token of each density. */
const ROW_HEIGHTS = { compact: 28, comfortable: 36 } as const

const BAR = "before:absolute before:inset-y-0 before:left-0 before:w-1"
const BARS: Readonly<Record<keyof typeof MARK_FILLS, string>> = {
  red: "before:bg-method-delete",
  orange: "before:bg-severity-high",
  yellow: "before:bg-warning",
  green: "before:bg-success",
  blue: "before:bg-info",
  purple: "before:bg-method-other",
  gray: "before:bg-muted-foreground",
}

const rowClass = ({ color, context }: TrafficRow) =>
  cn(
    context.in_scope === false && "text-muted-foreground",
    isMarkColor(color) && [BAR, BARS[color]]
  )

/** The table of requests, connected to the list, the selection and the chosen columns. */
export function RequestTable({
  traffic,
  state,
  activeIndex,
  tableRef,
  onChoose,
  onChooseAll,
  onOpen,
}: {
  traffic: Traffic
  state: ListState
  activeIndex: number | null
  tableRef: React.RefObject<VirtualTableHandle | null>
  onChoose: (
    index: number,
    choice: { extend: boolean; toggle: boolean }
  ) => void
  onChooseAll: () => void
  onOpen: () => void
}) {
  const { source, list, selection, sort, setSort, columns, setColumns } =
    traffic
  const { density } = useAppearance().appearance
  const custom = React.useMemo(
    () => columns.filter(({ isShown, header }) => isShown && header !== null),
    [columns]
  )
  const customIds = custom.map(({ id }) => id).join("\n")
  const values = React.useMemo(
    () =>
      new HeaderValues(
        source,
        custom.flatMap(({ header }) => (header ? [header] : []))
      ),
    // The widths change often, and only the names decide what to load.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [source, customIds]
  )
  const version = React.useSyncExternalStore(
    values.subscribe,
    values.getVersion
  )
  const range = React.useRef<[number, number]>([0, 0])

  const wantHeaders = React.useEffectEvent(() => {
    const [first, end] = range.current
    const ids = Array.from(
      { length: end - first },
      (_, index) => list.rowAt(first + index)?.id
    )
    values.want(ids.filter((id) => id !== undefined))
  })
  React.useEffect(() => wantHeaders(), [values, state.revision])

  // PERF: A drawn row is kept while its handlers stay the same.
  const choose = useStable(onChoose)
  const open = useStable(onOpen)
  const places = customIds.split("\n")
  const renderCell = React.useCallback(
    (row: TrafficRow, column: string) =>
      trafficCell(row, column, values.valueOf(row.id, places.indexOf(column))),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [values, version, customIds]
  )

  return (
    <VirtualTable
      ref={tableRef}
      label={t("pane.trafficTable")}
      headerHint={t("traffic.headerHint")}
      columns={React.useMemo(() => tableColumns(columns), [columns])}
      rowCount={state.count}
      isCountExact={state.isCountExact}
      rowHeight={ROW_HEIGHTS[density]}
      rowAt={(index) => list.rowAt(index)}
      renderCell={renderCell}
      rowClass={rowClass}
      isSelected={({ id }) => selection.rows.has(id)}
      activeIndex={activeIndex}
      onChoose={choose}
      onChooseAll={onChooseAll}
      onOpen={open}
      sort={
        sort && {
          column: columnOfSort(sort.field) ?? "",
          descending: sort.descending,
        }
      }
      onSort={(column) => {
        const field = sortFieldOf(column)
        if (field === null) return
        // Largest or newest first, then the other way, then the order of the query again.
        setSort(
          sort?.field !== field
            ? { field, descending: true }
            : sort.descending
              ? { field, descending: false }
              : null
        )
      }}
      onResize={(id, width) =>
        setColumns((old) =>
          old.map((column) =>
            column.id === id ? { ...column, width } : column
          )
        )
      }
      onMove={(id, to) => setColumns((old) => moveColumn(old, id, to))}
      onRange={(first, end) => {
        range.current = [first, end]
        list.want(first, end)
        wantHeaders()
      }}
      onTopChange={(isAtTop) => list.setAtTop(isAtTop)}
    />
  )
}

/** Keeps one function for the whole life of a component, which always runs the latest version. */
function useStable<Arguments extends unknown[]>(
  latest: (...args: Arguments) => void
): (...args: Arguments) => void {
  const ref = React.useRef(latest)
  React.useLayoutEffect(() => {
    ref.current = latest
  })
  return React.useCallback((...args: Arguments) => ref.current(...args), [])
}
