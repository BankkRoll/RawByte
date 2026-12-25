/**
 * Tabs and split panes as plain data.
 *
 * Every function returns a new layout, or the same object when nothing changes, so callers can tell
 * whether an action did something. These rules always hold:
 *
 * - A pane without tabs exists only when it is the whole workspace.
 * - A split has at least two children, and no child splits in the same direction.
 * - The active tab of a pane is one of its tabs, and the active pane exists.
 */
import type { AreaId } from "@/areas/areas"
import type { ViewId } from "@/areas/layouts"

/** One open tab. */
export type Tab = { id: string; area: AreaId; view: ViewId | null }

/** A group of tabs that share one place on screen. */
export type Pane = {
  kind: "pane"
  id: string
  tabs: readonly Tab[]
  activeTab: string | null
}

/** Panes or further splits, side by side (`row`) or stacked (`column`). */
export type Split = {
  kind: "split"
  id: string
  direction: "row" | "column"
  children: readonly LayoutNode[]
}

/** One part of the workspace. */
export type LayoutNode = Pane | Split

/** The whole workspace. */
export type Layout = {
  root: LayoutNode
  activePane: string
  /** The number for the next id. Ids are never reused. */
  nextId: number
}

/** Where a dropped tab goes: into the pane, or beside one of its edges. */
export type DropPlace = "center" | "left" | "right" | "top" | "bottom"

/** More panes than this would each be too small to use. */
export const MAX_PANES = 4

/** Creates a workspace with one tab. */
export function createLayout(area: AreaId): Layout {
  const pane: Pane = {
    kind: "pane",
    id: "pane-1",
    tabs: [{ id: "tab-2", area, view: null }],
    activeTab: "tab-2",
  }
  return { root: pane, activePane: pane.id, nextId: 3 }
}

/** Lists the panes in reading order. */
export function panesOf(node: LayoutNode): Pane[] {
  return node.kind === "pane" ? [node] : node.children.flatMap(panesOf)
}

/** Returns the pane that has the focus. */
export function activePaneOf(layout: Layout): Pane {
  const panes = panesOf(layout.root)
  const pane = panes.find(({ id }) => id === layout.activePane) ?? panes[0]
  if (!pane) throw new Error("a layout always has a pane")
  return pane
}

/** Returns the visible tab of a pane. */
export function activeTabOf(pane: Pane): Tab | null {
  return pane.tabs.find(({ id }) => id === pane.activeTab) ?? null
}

/** Counts the panes that a layout needs next to each other and on top of each other. */
export function gridOf(node: LayoutNode): { columns: number; rows: number } {
  if (node.kind === "pane") return { columns: 1, rows: 1 }
  const sizes = node.children.map(gridOf)
  const sum = (values: number[]) => values.reduce((a, b) => a + b, 0)
  const columns = sizes.map((size) => size.columns)
  const rows = sizes.map((size) => size.rows)
  return node.direction === "row"
    ? { columns: sum(columns), rows: Math.max(...rows) }
    : { columns: Math.max(...columns), rows: sum(rows) }
}

/** Shows an area: its open tab when there is one, and a new tab in the active pane otherwise. */
export function openArea(layout: Layout, area: AreaId): Layout {
  const active = activePaneOf(layout)
  const others = panesOf(layout.root).filter((pane) => pane !== active)
  for (const pane of [active, ...others]) {
    const current = activeTabOf(pane)
    const tab =
      current?.area === area
        ? current
        : pane.tabs.find((candidate) => candidate.area === area)
    if (tab) return activateTab(layout, tab.id)
  }
  return addTab(layout, active.id, area)
}

/** Opens another tab of the area on screen, or Traffic when there is none. */
export function newTab(layout: Layout): Layout {
  const pane = activePaneOf(layout)
  return addTab(layout, pane.id, activeTabOf(pane)?.area ?? "traffic")
}

/** Shows a tab and moves the focus to its pane. */
export function activateTab(layout: Layout, tabId: string): Layout {
  const pane = paneWith(layout, tabId)
  if (!pane) return layout
  if (pane.activeTab === tabId) return focusPane(layout, pane.id)
  return {
    ...layout,
    activePane: pane.id,
    root: replacePane(layout.root, pane.id, { ...pane, activeTab: tabId }),
  }
}

/** Moves to the tab before (-1) or after (1) the current one, and wraps around. */
export function cycleTab(layout: Layout, step: 1 | -1): Layout {
  const { tabs, activeTab } = activePaneOf(layout)
  const index = tabs.findIndex(({ id }) => id === activeTab)
  const next = tabs.at((index + step) % tabs.length)
  return next && tabs.length > 1 ? activateTab(layout, next.id) : layout
}

/** Closes a tab. An emptied pane disappears, unless it is the last one. */
export function closeTab(layout: Layout, tabId: string): Layout {
  const pane = paneWith(layout, tabId)
  if (!pane) return layout
  return settle({
    ...layout,
    root: replacePane(layout.root, pane.id, withoutTab(pane, tabId)),
  })
}

/** Remembers the view that a tab shows. */
export function setView(layout: Layout, tabId: string, view: ViewId): Layout {
  const pane = paneWith(layout, tabId)
  const tab = pane?.tabs.find(({ id }) => id === tabId)
  if (!pane || !tab || tab.view === view) return layout
  return {
    ...layout,
    root: replacePane(layout.root, pane.id, {
      ...pane,
      tabs: pane.tabs.map((other) =>
        other === tab ? { ...tab, view } : other
      ),
    }),
  }
}

/** Gives a pane the focus. */
export function focusPane(layout: Layout, paneId: string): Layout {
  const isKnown = panesOf(layout.root).some(({ id }) => id === paneId)
  return !isKnown || layout.activePane === paneId
    ? layout
    : { ...layout, activePane: paneId }
}

/** Gives the next pane in reading order the focus, and wraps around. */
export function focusNextPane(layout: Layout): Layout {
  const next = nextPane(layout)
  return next ? focusPane(layout, next.id) : layout
}

/** Splits the active pane and opens the same area in the new half. */
export function splitPane(
  layout: Layout,
  direction: Split["direction"]
): Layout {
  const pane = activePaneOf(layout)
  const tab = activeTabOf(pane)
  if (!tab || panesOf(layout.root).length >= MAX_PANES) return layout
  const copy: Tab = { ...tab, id: `tab-${layout.nextId}` }
  return insertBeside(
    { ...layout, nextId: layout.nextId + 1 },
    pane.id,
    direction === "row" ? "right" : "bottom",
    copy
  )
}

/** Moves the active tab into the next pane. */
export function moveTabToNextPane(layout: Layout): Layout {
  const tab = activePaneOf(layout).activeTab
  const next = nextPane(layout)
  return tab !== null && next ? moveTab(layout, tab, next.id, "center") : layout
}

/**
 * Moves a tab into a pane, or into a new pane beside it.
 *
 * @param layout The current layout.
 * @param tabId The tab to move.
 * @param paneId The pane that it was dropped on.
 * @param place The part of the pane that it was dropped on.
 * @param before Puts the tab before this one instead of at the end.
 */
export function moveTab(
  layout: Layout,
  tabId: string,
  paneId: string,
  place: DropPlace,
  before: string | null = null
): Layout {
  const source = paneWith(layout, tabId)
  const tab = source?.tabs.find(({ id }) => id === tabId)
  const target = panesOf(layout.root).find(({ id }) => id === paneId)
  if (!source || !tab || !target || before === tabId) return layout

  if (place === "center") {
    const without = source === target ? withoutTab(source, tabId) : target
    if (source === target && before === null && source.tabs.at(-1) === tab) {
      return activateTab(layout, tabId)
    }
    const index = without.tabs.findIndex(({ id }) => id === before)
    const at = index === -1 ? without.tabs.length : index
    const tabs = [...without.tabs.slice(0, at), tab, ...without.tabs.slice(at)]
    const emptied =
      source === target
        ? layout.root
        : replacePane(layout.root, source.id, withoutTab(source, tabId))
    return settle({
      ...layout,
      activePane: target.id,
      root: replacePane(emptied, target.id, {
        ...target,
        tabs,
        activeTab: tabId,
      }),
    })
  }

  const isOnlyTab = source.tabs.length === 1
  if (source === target && isOnlyTab) return layout
  const count = panesOf(layout.root).length - (isOnlyTab ? 1 : 0)
  if (count >= MAX_PANES) return layout
  return settle(
    insertBeside(
      {
        ...layout,
        root: replacePane(layout.root, source.id, withoutTab(source, tabId)),
      },
      target.id,
      place,
      tab
    )
  )
}

function addTab(layout: Layout, paneId: string, area: AreaId): Layout {
  const tab: Tab = { id: `tab-${layout.nextId}`, area, view: null }
  const pane = panesOf(layout.root).find(({ id }) => id === paneId)
  if (!pane) return layout
  return {
    activePane: paneId,
    nextId: layout.nextId + 1,
    root: replacePane(layout.root, paneId, {
      ...pane,
      tabs: [...pane.tabs, tab],
      activeTab: tab.id,
    }),
  }
}

function paneWith(layout: Layout, tabId: string): Pane | undefined {
  return panesOf(layout.root).find((pane) =>
    pane.tabs.some(({ id }) => id === tabId)
  )
}

function nextPane(layout: Layout): Pane | undefined {
  const panes = panesOf(layout.root)
  const index = panes.findIndex(({ id }) => id === layout.activePane)
  return panes.length > 1 ? panes[(index + 1) % panes.length] : undefined
}

/** Closing the active tab shows its right neighbor, or the left one at the end. */
function withoutTab(pane: Pane, tabId: string): Pane {
  const index = pane.tabs.findIndex(({ id }) => id === tabId)
  const tabs = pane.tabs.filter(({ id }) => id !== tabId)
  const neighbor = tabs[index] ?? tabs.at(-1)
  return {
    ...pane,
    tabs,
    activeTab:
      pane.activeTab === tabId ? (neighbor?.id ?? null) : pane.activeTab,
  }
}

function replacePane(
  node: LayoutNode,
  paneId: string,
  replacement: LayoutNode
): LayoutNode {
  if (node.kind === "pane") return node.id === paneId ? replacement : node
  return {
    ...node,
    children: node.children.map((child) =>
      replacePane(child, paneId, replacement)
    ),
  }
}

function insertBeside(
  layout: Layout,
  paneId: string,
  place: Exclude<DropPlace, "center">,
  tab: Tab
): Layout {
  const target = panesOf(layout.root).find(({ id }) => id === paneId)
  if (!target) return layout
  const pane: Pane = {
    kind: "pane",
    id: `pane-${layout.nextId}`,
    tabs: [tab],
    activeTab: tab.id,
  }
  const isFirst = place === "left" || place === "top"
  return settle({
    activePane: pane.id,
    nextId: layout.nextId + 2,
    root: replacePane(layout.root, paneId, {
      kind: "split",
      id: `split-${layout.nextId + 1}`,
      direction: place === "left" || place === "right" ? "row" : "column",
      children: isFirst ? [pane, target] : [target, pane],
    }),
  })
}

/** Restores the rules at the top of this file after a change. */
function settle(layout: Layout): Layout {
  const root = simplify(layout.root) ?? {
    kind: "pane" as const,
    id: layout.activePane,
    tabs: [],
    activeTab: null,
  }
  const panes = panesOf(root)
  const isKnown = panes.some(({ id }) => id === layout.activePane)
  return {
    ...layout,
    root,
    activePane: isKnown ? layout.activePane : (panes[0]?.id ?? root.id),
  }
}

function simplify(node: LayoutNode): LayoutNode | null {
  if (node.kind === "pane") return node.tabs.length === 0 ? null : node
  const children = node.children
    .map(simplify)
    .filter((child) => child !== null)
    .flatMap((child) =>
      child.kind === "split" && child.direction === node.direction
        ? child.children
        : [child]
    )
  if (children.length <= 1) return children[0] ?? null
  return { ...node, children }
}
