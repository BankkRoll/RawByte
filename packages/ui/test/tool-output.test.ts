import { describe, expect, it } from "vitest"

import { fileTreeOf } from "../src/lib/file-tree.ts"
import { readStackTrace } from "../src/lib/stack-trace.ts"
import { withoutColors } from "../src/lib/terminal.ts"

describe("withoutColors", () => {
  it("takes out colors and leaves every other control code to be labeled", () => {
    expect(withoutColors("\u001b[1;32mok\u001b[0m\r\n")).toBe("ok\n")
    expect(withoutColors("\u001b[2J\u001b]0;x\u0007")).toBe(
      "\u001b[2J\u001b]0;x\u0007"
    )
  })
})

describe("readStackTrace", () => {
  it.each([
    ["    at check (/srv/app/orders.js:42:13)", "frame", false],
    ["    at next (/srv/node_modules/express/router.js:1:1)", "frame", true],
    ['  File "/usr/lib/python3/x.py", line 3', "frame", true],
    ["#0 /srv/app/index.php(12): run()", "frame", false],
    ["TypeError: x is undefined", "message", false],
  ])("reads %s", (text, kind, isLibrary) => {
    expect(readStackTrace(text)).toEqual([{ text, kind, isLibrary }])
  })

  it("stays fast and small with endless input", () => {
    const start = performance.now()
    const lines = readStackTrace(
      `${" ".repeat(50_000)}in ${"a ".repeat(50_000)}\n`.repeat(600)
    )
    expect(lines).toHaveLength(500)
    expect(performance.now() - start).toBeLessThan(500)
  })
})

describe("fileTreeOf", () => {
  it("nests folders and joins those with only one folder in them", () => {
    const [folder, file] = fileTreeOf([
      { path: "src/a/b.ts", note: "3" },
      { path: "README" },
    ])
    expect(folder).toMatchObject({ name: "src/a", path: "src/a" })
    expect(folder?.children).toEqual([
      { name: "b.ts", path: "src/a/b.ts", note: "3", children: null },
    ])
    expect(file?.children).toBeNull()
  })

  it("does not nest a hostile path without end", () => {
    let [node] = fileTreeOf([{ path: "x/".repeat(10_000) }, { path: "x/y" }])
    let depth = 0
    while (node?.children) {
      node = node.children[0]
      depth += 1
    }
    expect(depth).toBeLessThanOrEqual(8)
  })
})
