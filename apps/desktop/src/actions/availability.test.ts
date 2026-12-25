import { expect, it } from "vitest"

import { ACTIONS, isLocal, STOP_ACTION } from "./actions.ts"
import { type Situation, unavailableReason } from "./availability.ts"

const situation: Situation = {
  engine: "disconnected",
  tabs: 2,
  panes: 2,
  hasRoomForRailLabels: true,
}

it("gives a reason for every action that needs the missing engine", () => {
  for (const { id } of ACTIONS.filter((action) => !isLocal(action.id))) {
    expect(unavailableReason(id, situation), id).toMatch(/engine/i)
    expect(
      unavailableReason(id, { ...situation, engine: "connected" }),
      id
    ).toBeNull()
  }
  expect(unavailableReason(STOP_ACTION, situation)).not.toBeNull()
})

it("keeps local actions available without the engine", () => {
  for (const { id } of ACTIONS.filter((action) => isLocal(action.id))) {
    expect(unavailableReason(id, situation), id).toBeNull()
  }
})

it("explains limits of tabs, panes and width", () => {
  const empty = { ...situation, tabs: 0, panes: 1 }
  expect(unavailableReason("tabs.close", empty)).toMatch(/No tab/)
  expect(unavailableReason("tabs.splitRight", empty)).toMatch(/No tab/)
  expect(unavailableReason("tabs.nextPane", empty)).toMatch(/one pane/)
  expect(unavailableReason("tabs.next", { ...situation, tabs: 1 })).toMatch(
    /one tab/
  )
  expect(
    unavailableReason("tabs.splitDown", { ...situation, panes: 4 })
  ).toMatch(/4 panes/)
  expect(
    unavailableReason("view.railLabels", {
      ...situation,
      hasRoomForRailLabels: false,
    })
  ).toMatch(/narrow/)
})
