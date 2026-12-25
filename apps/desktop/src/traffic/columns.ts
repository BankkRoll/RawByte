/** Which columns the traffic table can show, and the choices of the person. */
import type { TableColumn } from "@rawbyte/ui/lib/table-columns"

import type { ColumnId } from "@/areas/layouts"
import { t } from "@/messages"

import type { HeaderColumn, SortField } from "./source.ts"

type BuiltIn = {
  id: ColumnId
  width: number
  priority: number
  isNumber?: boolean
  grows?: boolean
  sort?: SortField
  isHidden?: boolean
}

const BUILT_IN = [
  { id: "number", width: 76, isNumber: true, priority: 3 },
  { id: "time", width: 104, isNumber: true, priority: 5, sort: "time" },
  { id: "method", width: 72, priority: 1, sort: "method" },
  { id: "host", width: 176, priority: 1, sort: "host" },
  { id: "path", width: 128, priority: 1, grows: true, sort: "path" },
  { id: "status", width: 60, isNumber: true, priority: 1, sort: "status" },
  { id: "type", width: 88, priority: 4, sort: "response.type" },
  {
    id: "size",
    width: 80,
    isNumber: true,
    priority: 2,
    sort: "response.size",
  },
  {
    id: "duration",
    width: 88,
    isNumber: true,
    priority: 4,
    sort: "duration",
  },
  { id: "identity", width: 104, priority: 7 },
  { id: "source", width: 88, priority: 6 },
  { id: "tags", width: 128, priority: 5 },
  { id: "title", width: 160, priority: 8, isHidden: true },
  { id: "redirect", width: 160, priority: 8, isHidden: true },
  { id: "port", width: 60, isNumber: true, priority: 8, isHidden: true },
  { id: "requestSize", width: 96, isNumber: true, priority: 8, isHidden: true },
  { id: "requestType", width: 104, priority: 8, isHidden: true },
  { id: "comments", width: 80, isNumber: true, priority: 8, isHidden: true },
  { id: "credentials", width: 96, priority: 8, isHidden: true },
] as const satisfies readonly BuiltIn[]

/** Names a built-in column. */
export type BuiltInColumn = (typeof BUILT_IN)[number]["id"]

const DEFINITIONS: ReadonlyMap<string, BuiltIn> = new Map(
  BUILT_IN.map((column) => [column.id, column])
)

/** One column with the choices of the person. */
export type ChosenColumn = {
  id: string
  width: number
  isShown: boolean
  /** Whether the person asked for it. It then stays, however narrow the table gets. */
  isWanted: boolean
  /** The header that fills a custom column. */
  header: HeaderColumn | null
}

/** The columns that a new table has. */
export const DEFAULT_COLUMNS: readonly ChosenColumn[] = BUILT_IN.map(
  (column) => ({
    id: column.id,
    width: column.width,
    isShown: !("isHidden" in column),
    isWanted: false,
    header: null,
  })
)

/** Whether an id names a built-in column. */
export function isBuiltIn(id: string): id is BuiltInColumn {
  return DEFINITIONS.has(id)
}

/** Returns the field that a column sorts by, or null. */
export function sortFieldOf(id: string): SortField | null {
  return DEFINITIONS.get(id)?.sort ?? null
}

/** Finds the column that shows a field. */
export function columnOfSort(field: SortField): string | null {
  return BUILT_IN.find((column) => sortFieldOf(column.id) === field)?.id ?? null
}

/** Returns the name of a column. */
export function columnName(column: ChosenColumn): string {
  return isBuiltIn(column.id)
    ? t(`column.${column.id}`)
    : (column.header?.name ?? column.id)
}

/** Whether text is a header name by the rules of HTTP. */
export function isHeaderName(text: string): boolean {
  return /^[\w!#$%&'*+.^`|~-]{1,100}$/.test(text)
}

/** Builds a column that shows a header. */
export function headerColumn(header: HeaderColumn): ChosenColumn {
  return {
    id: `${header.side}.header:${header.name.toLowerCase()}`,
    width: 160,
    isShown: true,
    isWanted: true,
    header,
  }
}

/** Turns the choices into what the table draws. */
export function tableColumns(
  columns: readonly ChosenColumn[]
): readonly TableColumn[] {
  return columns
    .filter(({ isShown }) => isShown)
    .map((column) => {
      const built = DEFINITIONS.get(column.id)
      return {
        id: column.id,
        label: columnName(column),
        width: column.width,
        grows: built?.grows ?? false,
        isNumber: built?.isNumber ?? false,
        isSortable: built?.sort !== undefined,
        priority: column.isWanted ? 1 : (built?.priority ?? 1),
      }
    })
}
