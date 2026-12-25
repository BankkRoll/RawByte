import { readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import { APPROVALS, SITUATIONS } from "../src/components/approvals.tsx"
import { SAMPLES, type ApprovalRow, type Breadth } from "../src/data/samples.ts"

const PAGE = ["..", "src", "content", "docs", "concepts"]

const KINDS: Record<Breadth, string> = {
  same_command: "Same command, 25 times",
  same_place: "Same host, 250 requests",
  same_target: "Same target, 50 requests",
  same_action: "Same action, 10 times",
}

const describeKind = ({ breadth, ask }: ApprovalRow) =>
  breadth ? KINDS[breadth] : ask === "allow" ? "Not needed" : "Never"

describe("the decision table", () => {
  it("is the same on the documentation page as in the code", () => {
    const lines = readFileSync(
      join(import.meta.dirname, ...PAGE, "permissions-and-approvals.md"),
      "utf8"
    )
      .split("## The decision table")[1]
      ?.split(/\r?\n/)
      .filter((line) => line.startsWith("|"))
      .slice(2)
    const written = lines?.map((line) =>
      line
        .split("|")
        .slice(1, -1)
        .map((cell) => cell.trim())
    )
    const expected = SAMPLES.approvals.map((row) => [
      SITUATIONS[row.situation],
      APPROVALS[row.person].text,
      APPROVALS[row.watch].text,
      APPROVALS[row.ask].text,
      APPROVALS[row.auto_in_scope].text,
      describeKind(row),
    ])
    expect(written?.slice(0, expected.length)).toEqual(expected)
  })

  it("never offers a rule for what needs a new answer each time", () => {
    for (const situation of ["change_controls", "delete_for_good"]) {
      const row = SAMPLES.approvals.find((row) => row.situation === situation)
      expect(row).toMatchObject({ breadth: null, dialog: true })
    }
  })
})
