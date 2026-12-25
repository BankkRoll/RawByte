/** One column of a virtual table. */
export type TableColumn = {
  id: string
  /** Name in the header. It may come from a person, so it is drawn as plain text. */
  label: string
  /** Width in CSS pixels. A growing column takes at least this much. */
  width: number
  /** Takes the room that is left over. */
  grows?: boolean
  /** Numbers that people compare are aligned at the end. */
  isNumber?: boolean
  isSortable?: boolean
  /**
   * When the table gets narrow, columns with a higher number leave first. A column with 1 always
   * stays, and the table scrolls sideways if even those do not fit.
   */
  priority: number
}

/** Narrowest column, so that its header can still be used. */
export const MIN_COLUMN_WIDTH = 40

/** Widest column that dragging can make. */
export const MAX_COLUMN_WIDTH = 1_200

/** Keeps a width within the limits of a column. */
export function columnWidth(width: number): number {
  return Math.round(
    Math.min(MAX_COLUMN_WIDTH, Math.max(MIN_COLUMN_WIDTH, width))
  )
}

/**
 * Leaves out the least important columns until the rest fit.
 *
 * @param columns All chosen columns in order.
 * @param room Width of the table, or null while it is unknown.
 */
export function fitColumns(
  columns: readonly TableColumn[],
  room: number | null
): readonly TableColumn[] {
  if (room === null) return columns
  let kept = columns
  const widthOf = (list: readonly TableColumn[]) =>
    list.reduce((sum, { width }) => sum + width, 0)
  while (widthOf(kept) > room) {
    const lowest = Math.max(...kept.map(({ priority }) => priority))
    if (lowest <= 1) break
    kept = kept.filter(({ priority }) => priority < lowest)
  }
  return kept
}

/**
 * Moves a column to the place of another one.
 *
 * @returns The new order, or the same list when a name is unknown.
 */
export function moveColumn<Column extends { id: string }>(
  columns: readonly Column[],
  id: string,
  to: string
): readonly Column[] {
  const from = columns.findIndex((column) => column.id === id)
  const target = columns.findIndex((column) => column.id === to)
  const column = columns[from]
  if (!column || target < 0 || from === target) return columns
  const rest = columns.filter((other) => other !== column)
  return [...rest.slice(0, target), column, ...rest.slice(target)]
}
