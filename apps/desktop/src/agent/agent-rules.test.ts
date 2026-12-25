/** The small decisions behind the agent screens. */
import { describe, expect, it } from "vitest"

import {
  message,
  MODELS,
  QUESTION,
  RUN_MESSAGES,
  textPart,
} from "@/gallery/agent/sample-messages"
import { REPLAY_APPROVAL, SCOPE_APPROVAL } from "@/gallery/approval/samples"

import { ageOf, cost, duration, modelFacts, readCount } from "./format.ts"
import { canUse, findModel, firstChoice } from "./model-choice.ts"
import { overviewOf } from "./overview.ts"
import { groupParts } from "./part-groups.ts"
import type { Model, Provider } from "./source.ts"
import { placeAwayFrom, waitingNow } from "./waiting.ts"

const approvals = [REPLAY_APPROVAL.approval, SCOPE_APPROVAL.approval]

describe("waitingNow", () => {
  it("begins with the oldest approval and counts everything", () => {
    expect(waitingNow(null, approvals, [QUESTION])).toMatchObject({
      kind: "approval",
      value: { id: "apr_replay" },
      count: 3,
    })
    expect(waitingNow(null, [], [])).toBeNull()
  })

  it("keeps what is on screen when something more urgent arrives", () => {
    expect(waitingNow(QUESTION.id, approvals, [QUESTION])).toMatchObject({
      kind: "question",
    })
    expect(waitingNow("gone", approvals, [])).toMatchObject({
      value: { id: "apr_replay" },
    })
  })
})

describe("placeAwayFrom", () => {
  it("never covers the pointer", () => {
    for (let pointer = 0; pointer <= 1; pointer += 0.01) {
      const { side, share } = placeAwayFrom(pointer)
      const isUnder = side === "top" ? pointer <= share : pointer >= 1 - share
      expect(isUnder, String(pointer)).toBe(false)
      expect(share).toBeGreaterThanOrEqual(0.45)
    }
  })

  it("stands at the bottom when the pointer is elsewhere", () => {
    for (const pointer of [null, -0.1, 1.2]) {
      expect(placeAwayFrom(pointer).side).toBe("bottom")
    }
  })
})

describe("groupParts", () => {
  it("joins neighbors only", () => {
    const tools =
      RUN_MESSAGES[1]?.parts.filter(({ kind }) => kind === "tool") ?? []
    const groups = groupParts([
      ...tools.slice(0, 2),
      textPart("x", ""),
      ...tools.slice(2),
    ])
    expect(
      groups.map((group) => (group.kind === "tools" ? group.parts.length : 0))
    ).toEqual([2, 0, 1])
  })
})

describe("overviewOf", () => {
  it("collects the plan, its specialists and each piece of evidence once", () => {
    const { plan, specialists, evidence } = overviewOf(RUN_MESSAGES)
    expect(plan).toMatchObject({ message: "msg_2", plan: { version: 2 } })
    expect(specialists.map(({ id }) => id)).toEqual(["a1"])
    expect(evidence.map(({ id }) => id)).toEqual(["exc_1042"])
  })

  it("leaves out specialists of an older run", () => {
    const [, run] = RUN_MESSAGES
    const plan = run?.parts.filter(({ kind }) => kind === "plan") ?? []
    const later = message(9, "agent", plan)
    expect(overviewOf([...RUN_MESSAGES, later]).specialists).toEqual([])
  })
})

describe("models", () => {
  const [local, keyed] = MODELS.providers as [Provider, Provider]
  const [known, unknown] = local.models as [Model, Model]

  it("says nothing about what nobody stated", () => {
    expect(modelFacts(unknown)).toEqual([])
    expect(modelFacts(known)).toContain("Tools")
    expect(modelFacts({ ...known, can_use_tools: false })).toContain("No tools")
  })

  it("begins with the options that a model has, and no others", () => {
    expect(firstChoice(local, unknown)).toMatchObject({
      effort: null,
      thinking: null,
    })
    const [large] = keyed.models as [Model]
    expect(firstChoice(keyed, large)).toMatchObject({
      effort: "medium",
      thinking: true,
    })
  })

  it("lets local only win over a connected provider", () => {
    expect(canUse(keyed, false)).toBe(true)
    expect(canUse(keyed, true)).toBe(false)
    expect(canUse(local, true)).toBe(true)
    for (const provider of MODELS.providers.slice(2)) {
      expect(canUse(provider, false), provider.id).toBe(false)
    }
  })

  it("finds nothing for a model that is gone", () => {
    const choice = firstChoice(local, known)
    expect(findModel(MODELS, choice)?.model).toBe(known)
    expect(findModel(MODELS, { ...choice, model: "gone" })).toBeNull()
    expect(findModel(null, choice)).toBeNull()
  })
})

describe("formats", () => {
  it("writes durations", () => {
    expect([340, 4_200, 59_960, 185_000].map(duration)).toEqual([
      "340 ms",
      "4.2 s",
      "1 min 0 s",
      "3 min 5 s",
    ])
  })

  it("keeps small amounts apart from zero and accepts unknown currencies", () => {
    expect(cost({ amount: 0.0042, currency: "USD" })).toBe("$0.0042")
    expect(cost({ amount: 2, currency: "USD" })).toBe("$2.00")
    expect(cost({ amount: 2, currency: "credits" })).toBe("2 credits")
  })

  it("sorts by calendar day and not by 24 hours", () => {
    const now = new Date(2026, 11, 25, 0, 30).getTime()
    const before = (hours: number) => ageOf(now - hours * 3_600_000, now)
    expect([0, 1, 30, 24 * 6, 24 * 9].map(before)).toEqual([
      "today",
      "yesterday",
      "week",
      "week",
      "older",
    ])
  })

  it("reads whole numbers only", () => {
    expect(readCount(" 40 ", 100)).toBe(40)
    for (const text of ["", "0", "-1", "1e3", "4.5", "101", "9".repeat(20)]) {
      expect(readCount(text, 100), text).toBeNull()
    }
    expect(readCount("0", 100, 0)).toBe(0)
  })
})
