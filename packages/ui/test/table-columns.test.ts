import { expect, it } from "vitest"

import {
  columnWidth,
  fitColumns,
  moveColumn,
  type TableColumn,
} from "../src/lib/table-columns.ts"

const column = (id: string, width: number, priority: number): TableColumn => ({
  id,
  label: id,
  width,
  priority,
})
const COLUMNS = [
  column("a", 100, 1),
  column("b", 100, 3),
  column("c", 100, 2),
  column("d", 100, 1),
]
const names = (columns: readonly { id: string }[]) =>
  columns.map(({ id }) => id).join("")

it("drops the least important columns first and keeps the rest in order", () => {
  expect(names(fitColumns(COLUMNS, 400))).toBe("abcd")
  expect(names(fitColumns(COLUMNS, 399))).toBe("acd")
  expect(names(fitColumns(COLUMNS, 250))).toBe("ad")
  expect(names(fitColumns(COLUMNS, 10))).toBe("ad")
  expect(names(fitColumns([], 10))).toBe("")
})

it("moves a column to the place of another", () => {
  expect(names(moveColumn(COLUMNS, "a", "c"))).toBe("bcad")
  expect(names(moveColumn(COLUMNS, "d", "a"))).toBe("dabc")
  expect(moveColumn(COLUMNS, "a", "x")).toBe(COLUMNS)
})

it("limits widths", () => {
  expect([columnWidth(-5), columnWidth(77.4), columnWidth(1e9)]).toEqual([
    40, 77, 1_200,
  ])
})
