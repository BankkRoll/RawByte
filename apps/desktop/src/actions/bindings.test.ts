import { describe, expect, it } from "vitest"

import {
  type Action,
  type ActionId,
  ACTIONS,
  isLocal,
  STOP_ACTION,
} from "./actions.ts"
import {
  actionFor,
  defaultBindings,
  findConflicts,
  rebind,
} from "./bindings.ts"
import { isReserved, type Platform, typesText } from "./chords.ts"

const PLATFORMS: Platform[] = ["windows", "macos", "linux"]

const find = (id: ActionId): Action => {
  const action = ACTIONS.find((candidate) => candidate.id === id)
  if (!action) throw new Error(`no action ${id}`)
  return action
}

describe.each(PLATFORMS)("built-in shortcuts on %s", (platform) => {
  const bindings = defaultBindings(platform)

  it("has no conflicts and nothing the system takes", () => {
    expect(findConflicts(bindings)).toEqual([])
    for (const chord of bindings.values()) {
      if (chord !== null) expect(isReserved(chord, platform)).toBe(false)
    }
  })

  it("never steals a typed character", () => {
    for (const action of ACTIONS) {
      const chord = bindings.get(action.id) ?? null
      if (chord !== null && typesText(chord)) {
        expect(action.when, action.id).toMatch(/not-typing|intercept-queue/)
      }
    }
  })

  it("can always stop traffic", () => {
    expect(bindings.get(STOP_ACTION)).toBeTruthy()
  })
})

describe("rebind", () => {
  const bindings = defaultBindings("linux")

  it("changes one action and leaves the original alone", () => {
    const result = rebind(bindings, find("view.agent"), "Mod+Y", "linux")
    if (result.status !== "changed") throw new Error(result.status)
    expect(actionFor(result.bindings, "Mod+Y")).toBe("view.agent")
    expect(actionFor(result.bindings, "Mod+J")).toBeNull()
    expect(actionFor(bindings, "Mod+J")).toBe("view.agent")
  })

  it("names the action that already uses a chord", () => {
    expect(rebind(bindings, find("view.agent"), "Mod+K", "linux")).toEqual({
      status: "conflict",
      with: "view.palette",
    })
  })

  it("accepts the chord that the action already has", () => {
    const result = rebind(bindings, find("view.agent"), "Mod+J", "linux")
    expect(result.status).toBe("changed")
  })

  it("never removes the stop shortcut, but lets it change", () => {
    const stop = find(STOP_ACTION)
    expect(rebind(bindings, stop, null, "linux").status).toBe("required")
    expect(rebind(bindings, stop, "X", "linux").status).toBe("types-text")
    expect(rebind(bindings, stop, "F9", "linux").status).toBe("changed")
  })

  it("does not let another action take over the stop chord", () => {
    const chord = bindings.get(STOP_ACTION) ?? null
    expect(rebind(bindings, find("tabs.new"), chord, "linux")).toEqual({
      status: "conflict",
      with: STOP_ACTION,
    })
  })

  it("rejects chords that the system keeps", () => {
    const action = find("view.agent")
    expect(rebind(bindings, action, "Alt+F4", "windows").status).toBe(
      "reserved"
    )
    expect(rebind(bindings, action, "Mod+Q", "macos").status).toBe("reserved")
  })
})

describe("action list", () => {
  it("has unique ids", () => {
    expect(new Set(ACTIONS.map(({ id }) => id)).size).toBe(ACTIONS.length)
  })

  it("leaves stopping and sending to the engine", () => {
    expect(isLocal(STOP_ACTION)).toBe(false)
    expect(isLocal("replay.send")).toBe(false)
    expect(isLocal("go.traffic")).toBe(true)
  })
})
