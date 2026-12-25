/**
 * Which exchanges are selected.
 *
 * The selection holds exchanges and not row numbers, so it stays on the same requests when rows
 * arrive, the order changes or the query changes.
 */
import type { ExchangeId, TrafficRow } from "./source.ts"

/** Most exchanges that can be selected together. */
export const MAX_SELECTED = 10_000

/** The selected exchanges, with the one that is open. */
export type Selection = {
  /** In the order in which they were selected. */
  rows: ReadonlyMap<ExchangeId, TrafficRow>
  /** The exchange that the keyboard is on and that the inspector shows. */
  active: ExchangeId | null
  /** Where a range starts. */
  anchor: ExchangeId | null
}

/** Nothing selected. */
export const NO_SELECTION: Selection = {
  rows: new Map(),
  active: null,
  anchor: null,
}

/** Selects one exchange and nothing else. */
export function selectOnly(row: TrafficRow): Selection {
  return { rows: new Map([[row.id, row]]), active: row.id, anchor: row.id }
}

/** Adds an exchange, or takes it out, and keeps the others. */
export function toggleRow(old: Selection, row: TrafficRow): Selection {
  const rows = new Map(old.rows)
  if (!rows.delete(row.id) && rows.size < MAX_SELECTED) rows.set(row.id, row)
  return { rows, active: row.id, anchor: row.id }
}

/** Selects a range. The place where it began stays, so that it can grow and shrink. */
export function selectRange(
  old: Selection,
  rows: readonly TrafficRow[],
  active: ExchangeId
): Selection {
  return {
    rows: new Map(rows.slice(0, MAX_SELECTED).map((row) => [row.id, row])),
    active,
    anchor: old.anchor ?? active,
  }
}
