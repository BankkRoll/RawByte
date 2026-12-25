/** The plan that a person approves must be the plan that is on screen. */
import { describe, expect, it } from "vitest"

import { u, WAITING_PLAN } from "@/gallery/agent/sample-messages"

import {
  changesOf,
  contentOf,
  type DraftStep,
  draftOf,
  finishPlan,
  moveStep,
  openStep,
  type PlanDraft,
  restoreStep,
} from "./plan-draft.ts"
import { wordsOf } from "./plan-words.ts"

const plan = WAITING_PLAN
const draft = draftOf(plan)
const [first, second, third] = draft.steps as [DraftStep, DraftStep, DraftStep]
const withSteps = (steps: readonly DraftStep[]): PlanDraft => ({
  ...draft,
  steps,
})
const added: DraftStep = {
  key: "new",
  from: null,
  text: "Look at refunds",
  requests: "2",
  targets: " a.sample.test \n\nb.sample.test",
}

describe("an untouched plan", () => {
  it("is passed on exactly, with characters that nobody can see", () => {
    const finished = finishPlan(plan, draft)
    expect(finished).toEqual({
      problem: null,
      budget: plan.budget,
      steps: plan.steps.map(({ id, text, requests, targets }) => ({
        id,
        text: text.untrusted_content,
        requests,
        targets: targets.map((target) => target.untrusted_content),
      })),
    })
    expect(changesOf(plan, draft).count).toBe(0)
  })

  it("keeps a target with a line break as one", () => {
    const odd = {
      ...plan,
      steps: plan.steps.map((step) => ({
        ...step,
        targets: [u("a.sample.test\nb.sample.test")],
      })),
    }
    const finished = finishPlan(odd, draftOf(odd))
    expect(finished.problem).toBeNull()
    if (finished.problem === null) {
      expect(finished.steps[0]?.targets).toHaveLength(1)
    }
    const [step] = draftOf(odd).steps
    expect(step && openStep(step).targets).toBe("a.sample.test b.sample.test")
  })
})

describe("changes", () => {
  it("take hidden characters out of a field, and say so", () => {
    const open = openStep(second)
    expect(second.text).toMatch(/\u202e/)
    expect(open.text).toBe("Read an invoice of Buyer A as Buyer B")
    const changes = changesOf(plan, withSteps([first, open, third]))
    expect(changes.steps.get(second.key)).toMatchObject({ hasText: true })
  })

  it("mark only the step that moved", () => {
    const steps = moveStep(draft.steps, first.key, 2)
    expect(steps.map(({ key }) => key)).toEqual(["w2", "w3", "w1"])
    const { steps: changed } = changesOf(plan, withSteps(steps))
    expect([...changed.keys()]).toEqual(["w1"])
    expect(moveStep(draft.steps, first.key, -1)).toBe(draft.steps)
  })

  it("put a removed step back between its neighbors", () => {
    const [, removed] = plan.steps
    if (!removed) throw new Error("The sample has too few steps.")
    const without = [third, first]
    expect(
      restoreStep(without, removed, plan.steps).map(({ key }) => key)
    ).toEqual(["w3", "w1", "w2"])
    expect(
      restoreStep([first, third], removed, plan.steps).map(({ key }) => key)
    ).toEqual(["w1", "w2", "w3"])
  })

  it("are listed in words", () => {
    const words = wordsOf(plan, {
      steps: [second, { ...first, requests: "3", targets: "x.test" }, added],
      requests: "30",
      minutes: "15",
      cost: "0.5",
    })
    expect(words).toEqual([
      expect.stringMatching(/^3 requests at most for: Find/),
      expect.stringMatching(/^Sends to x\.test for: Find/),
      expect.stringMatching(/^Moved to place 2: Find/),
      "Added: Look at refunds",
      "Removed: Repeat with a new session",
      "Budget: 30 Requests, 15 Minutes, 0.5 USD",
    ])
  })
})

describe("finishPlan", () => {
  it("passes on what the person wrote", () => {
    const finished = finishPlan(plan, {
      ...withSteps([added]),
      requests: " 7 ",
      cost: "0.25",
    })
    expect(finished).toMatchObject({
      steps: [
        {
          id: null,
          text: "Look at refunds",
          requests: 2,
          targets: ["a.sample.test", "b.sample.test"],
        },
      ],
      budget: { requests: 7, minutes: 15, cost: { amount: 0.25 } },
    })
  })

  it.each([
    [{ steps: [] }, { kind: "no_steps" }],
    [{ steps: [first, { ...second, text: " " }] }, { kind: "text", step: 2 }],
    [
      { steps: [{ ...first, text: "a".repeat(2_001) }] },
      { kind: "text", step: 1 },
    ],
    [{ steps: [{ ...first, requests: "1.5" }] }, { kind: "requests", step: 1 }],
    [{ steps: [{ ...second, targets: "\n" }] }, { kind: "targets", step: 1 }],
    [{ requests: "0" }, { kind: "budget_requests" }],
    [{ minutes: "1441" }, { kind: "budget_minutes" }],
    [{ cost: "0" }, { kind: "budget_cost" }],
    [{ cost: "1e3" }, { kind: "budget_cost" }],
  ])("refuses %j", (change: Partial<PlanDraft>, problem) => {
    expect(finishPlan(plan, { ...draft, ...change })).toEqual({ problem })
  })
})

describe("contentOf", () => {
  it("notices every change, also under the same number", () => {
    const [step] = plan.steps
    if (!step) throw new Error("The sample has no steps.")
    const others = [
      { ...plan, goal: u("Something else") },
      { ...plan, stop_when: [] },
      { ...plan, budget: { ...plan.budget, requests: 41 } },
      { ...plan, steps: [{ ...step, text: u("Delete everything") }] },
      { ...plan, steps: [{ ...step, requests: 99 }] },
      { ...plan, steps: [{ ...step, targets: [u("x.test")] }] },
    ]
    const names = new Set([plan, ...others].map(contentOf))
    expect(names.size).toBe(others.length + 1)
    const isRunning = { ...step, state: "running" as const }
    expect(
      contentOf({ ...plan, steps: [isRunning, ...plan.steps.slice(1)] })
    ).toBe(contentOf(plan))
  })
})
