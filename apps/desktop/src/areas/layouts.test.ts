import { expect, it } from "vitest"

import { ACTIONS } from "@/actions/actions"
import { en } from "@/messages/en"

import { AREAS, MORE_AREAS, RAIL_AREAS } from "./areas.ts"
import { LAYOUTS, type LayoutSpec } from "./layouts.ts"
import { panesOfSpec, smallestSize } from "./pane-layout.ts"

const views = Object.entries(LAYOUTS).flatMap(([area, specs]) =>
  specs.map((view) => ({ area, view }))
)

it("lays out every area except the ones with a screen of their own", () => {
  expect([...Object.keys(LAYOUTS), "agent", "settings"].sort()).toEqual(
    [...AREAS].sort()
  )
})

it("puts Callbacks, Browser and Decoder under More", () => {
  expect(MORE_AREAS).toEqual(["callbacks", "browser", "decoder"])
  expect(RAIL_AREAS).toHaveLength(11)
})

it("opens the first nine rail areas with Mod+1 to Mod+9", () => {
  RAIL_AREAS.slice(0, 9).forEach((area, index) => {
    const action = ACTIONS.find(({ id }) => id === `go.${area}`)
    expect(action?.keys).toBe(`Mod+${index + 1}`)
  })
})

it("gives every pane one empty text and uses each pane once", () => {
  const ids = views.flatMap(({ view }) =>
    panesOfSpec(view.layout).map(({ id }) => id)
  )
  expect(new Set(ids).size).toBe(ids.length)
  const texts = Object.keys(en).filter((key) => key.startsWith("empty."))
  expect(texts.sort()).toEqual(ids.map((id) => `empty.${id}`).sort())
})

it("fills every split completely", () => {
  const visit = (spec: LayoutSpec) => {
    if (spec.kind === "pane") return
    expect(spec.children.reduce((sum, child) => sum + child.size, 0)).toBe(100)
    spec.children.forEach(({ content }) => visit(content))
  }
  views.forEach(({ view }) => visit(view.layout))
})

it("keeps method, host, path and status in the narrowest traffic table", () => {
  const [table] = panesOfSpec(LAYOUTS.traffic[0].layout)
  const kept = table?.columns?.filter(({ priority }) => priority === 1)
  expect(kept?.map(({ id }) => id)).toEqual([
    "method",
    "host",
    "path",
    "status",
  ])
})

it("fits every area beside the icon rail in the smallest window", () => {
  for (const { area, view } of views) {
    expect(smallestSize(view.layout).width, area).toBeLessThanOrEqual(912)
  }
})
