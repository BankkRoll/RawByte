import { describe, expect, it } from "vitest"

import {
  activateTab,
  activePaneOf,
  activeTabOf,
  closeTab,
  createLayout,
  cycleTab,
  type DropPlace,
  focusNextPane,
  focusPane,
  gridOf,
  type Layout,
  type LayoutNode,
  MAX_PANES,
  moveTab,
  moveTabToNextPane,
  newTab,
  openArea,
  panesOf,
  setView,
  splitPane,
} from "./layout.ts"

const areas = (layout: Layout) =>
  panesOf(layout.root).map((pane) => pane.tabs.map(({ area }) => area))

/** Returns every broken rule of a layout. */
function problems(layout: Layout): string[] {
  const panes = panesOf(layout.root)
  const ids = panes.flatMap((pane) => [pane.id, ...pane.tabs.map((t) => t.id)])
  const found: string[] = []
  if (new Set(ids).size !== ids.length) found.push("duplicate id")
  if (panes.length > MAX_PANES) found.push("too many panes")
  if (!panes.some(({ id }) => id === layout.activePane)) {
    found.push("unknown active pane")
  }
  for (const pane of panes) {
    if (pane.tabs.length === 0 && pane !== layout.root) found.push("empty pane")
    if (pane.tabs.length > 0 && activeTabOf(pane) === null) {
      found.push("unknown active tab")
    }
  }
  const visit = (node: LayoutNode) => {
    if (node.kind === "pane") return
    if (node.children.length < 2) found.push("split with one child")
    for (const child of node.children) {
      if (child.kind === "split" && child.direction === node.direction) {
        found.push("nested split in one direction")
      }
      visit(child)
    }
  }
  visit(layout.root)
  return found
}

describe("areas and tabs", () => {
  it("opens an area once and then returns to its tab", () => {
    const start = createLayout("traffic")
    const replay = openArea(start, "replay")
    expect(areas(replay)).toEqual([["traffic", "replay"]])
    const back = openArea(replay, "traffic")
    expect(areas(back)).toEqual([["traffic", "replay"]])
    expect(activeTabOf(activePaneOf(back))?.area).toBe("traffic")
  })

  it("finds an open area in another pane", () => {
    const split = openArea(splitPane(createLayout("traffic"), "row"), "map")
    const first = panesOf(split.root)[0]?.id ?? ""
    const layout = openArea(focusPane(split, first), "map")
    expect(layout.activePane).not.toBe(first)
    expect(areas(layout)).toEqual([["traffic"], ["traffic", "map"]])
  })

  it("adds a tab of the current area", () => {
    expect(areas(newTab(createLayout("fuzz")))).toEqual([["fuzz", "fuzz"]])
  })

  it("cycles in both directions and wraps", () => {
    const layout = openArea(openArea(createLayout("traffic"), "replay"), "map")
    const area = (value: Layout) => activeTabOf(activePaneOf(value))?.area
    expect(area(cycleTab(layout, 1))).toBe("traffic")
    expect(area(cycleTab(layout, -1))).toBe("replay")
    expect(area(cycleTab(cycleTab(layout, 1), -1))).toBe("map")
    const single = createLayout("traffic")
    expect(cycleTab(single, 1)).toBe(single)
  })

  it("shows a neighbor after closing the active tab", () => {
    const layout = openArea(openArea(createLayout("traffic"), "replay"), "map")
    const middle = activePaneOf(layout).tabs[1]?.id ?? ""
    const closed = closeTab(activateTab(layout, middle), middle)
    expect(activeTabOf(activePaneOf(closed))?.area).toBe("map")
  })

  it("keeps an empty workspace usable after the last tab closes", () => {
    const start = createLayout("traffic")
    const empty = closeTab(start, activePaneOf(start).activeTab ?? "")
    expect(areas(empty)).toEqual([[]])
    expect(problems(empty)).toEqual([])
    expect(areas(newTab(empty))).toEqual([["traffic"]])
    expect(splitPane(empty, "row")).toBe(empty)
  })

  it("remembers the view of one tab only", () => {
    const layout = newTab(createLayout("traffic"))
    const id = activePaneOf(layout).activeTab ?? ""
    const changed = setView(layout, id, "intercept")
    expect(activePaneOf(changed).tabs.map(({ view }) => view)).toEqual([
      null,
      "intercept",
    ])
    expect(setView(changed, id, "intercept")).toBe(changed)
  })
})

describe("panes", () => {
  it("joins splits in one direction and nests the other", () => {
    const row = splitPane(splitPane(createLayout("traffic"), "row"), "row")
    expect(gridOf(row.root)).toEqual({ columns: 3, rows: 1 })
    const mixed = splitPane(row, "column")
    expect(gridOf(mixed.root)).toEqual({ columns: 3, rows: 2 })
    expect(problems(mixed)).toEqual([])
  })

  it("stops at the pane limit", () => {
    let layout = createLayout("traffic")
    for (let index = 0; index < 10; index += 1)
      layout = splitPane(layout, "row")
    expect(panesOf(layout.root)).toHaveLength(MAX_PANES)
    expect(splitPane(layout, "column")).toBe(layout)
  })

  it("removes a pane when its last tab leaves", () => {
    const layout = splitPane(createLayout("traffic"), "row")
    const moved = moveTabToNextPane(layout)
    expect(moved.root.kind).toBe("pane")
    expect(areas(moved)).toEqual([["traffic", "traffic"]])
  })

  it("moves the focus around", () => {
    const layout = splitPane(createLayout("traffic"), "row")
    expect(focusNextPane(focusNextPane(layout)).activePane).toBe(
      layout.activePane
    )
    const single = createLayout("traffic")
    expect(focusNextPane(single)).toBe(single)
  })
})

describe("moveTab", () => {
  const layout = openArea(openArea(createLayout("traffic"), "replay"), "map")
  const [first, second, third] = activePaneOf(layout).tabs.map(({ id }) => id)
  const pane = layout.activePane

  it("reorders within a pane", () => {
    const moved = moveTab(layout, third ?? "", pane, "center", first)
    expect(areas(moved)).toEqual([["map", "traffic", "replay"]])
    const toEnd = moveTab(layout, first ?? "", pane, "center")
    expect(areas(toEnd)).toEqual([["replay", "map", "traffic"]])
  })

  it.each([
    ["left", "row", [["replay"], ["traffic", "map"]]],
    ["right", "row", [["traffic", "map"], ["replay"]]],
    ["top", "column", [["replay"], ["traffic", "map"]]],
    ["bottom", "column", [["traffic", "map"], ["replay"]]],
  ] as const)("splits at the %s edge", (place, direction, expected) => {
    const moved = moveTab(layout, second ?? "", pane, place)
    expect(moved.root).toMatchObject({ kind: "split", direction })
    expect(areas(moved)).toEqual(expected)
  })

  it("ignores moves that change nothing or name unknown parts", () => {
    const single = createLayout("traffic")
    const only = activePaneOf(single)
    const tab = only.activeTab ?? ""
    expect(moveTab(single, tab, only.id, "left")).toBe(single)
    expect(moveTab(single, tab, only.id, "center")).toBe(single)
    expect(moveTab(single, "tab-99", only.id, "left")).toBe(single)
    expect(moveTab(single, tab, "pane-99", "left")).toBe(single)
  })
})

it("keeps its rules through 5,000 random changes", () => {
  let seed = 20_261_225
  const random = (limit: number) => {
    seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648
    return Math.floor((seed / 2_147_483_648) * limit)
  }
  const pick = <T>(values: readonly T[]): T => {
    const value = values[random(values.length)]
    if (value === undefined) throw new Error("nothing to pick")
    return value
  }
  const places: DropPlace[] = ["center", "left", "right", "top", "bottom"]
  let layout = createLayout("traffic")
  for (let step = 0; step < 5_000; step += 1) {
    const panes = panesOf(layout.root)
    const tabs = ["tab-0", ...panes.flatMap((p) => p.tabs.map(({ id }) => id))]
    const paneIds = panes.map(({ id }) => id)
    const change = pick([
      () => openArea(layout, pick(["traffic", "replay", "map", "fuzz"])),
      () => newTab(layout),
      () => closeTab(layout, pick(tabs)),
      () => closeTab(layout, pick(tabs)),
      () => activateTab(layout, pick(tabs)),
      () => cycleTab(layout, pick([1, -1])),
      () => splitPane(layout, pick(["row", "column"])),
      () => focusNextPane(layout),
      () => moveTabToNextPane(layout),
      () =>
        moveTab(
          layout,
          pick(tabs),
          pick(paneIds),
          pick(places),
          pick([null, pick(tabs)])
        ),
    ])
    layout = change()
    expect(problems(layout), `step ${step}`).toEqual([])
  }
})
