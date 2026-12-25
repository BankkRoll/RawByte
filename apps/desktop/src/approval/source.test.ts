import { expect, test } from "vitest"

import { type Choice, isSameChoice } from "./source"

test("two choices are the same only when they reach equally far", () => {
  const choices: Choice[] = [
    "once",
    "this_run",
    { project_until: 1 },
    { project_until: 2 },
  ]
  for (const [row, one] of choices.entries()) {
    for (const [column, other] of choices.entries()) {
      expect(isSameChoice(one, structuredClone(other))).toBe(row === column)
    }
  }
})
