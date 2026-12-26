import {
  Client,
  type Bridge,
  type Commands,
  type Request,
} from "@rawbyte/protocol"
import { describe, expect, it, vi } from "vitest"

import { createApprovalSource } from "./approval-source"
import { createPermissionsSource } from "./permissions-source"
import { createRemovalSource } from "./removal-source"

const project = `prj_${"1".repeat(32)}` as const
const id = `apr_${"2".repeat(32)}` as const

const error = (code: string) => ({
  code,
  reason: "Because.",
  sent: "nothing",
  retry: "pointless",
  next: null,
})

/** A client whose engine gives these answers, and what it was asked. */
function setup(answers: Record<string, unknown>) {
  const listeners = new Set<(notice: unknown) => void>()
  const requests: Request[] = []
  const bridge: Bridge = {
    call: (request) => {
      requests.push(request)
      const answer = answers[request.command]
      if (typeof answer === "string") {
        // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
        return Promise.reject(error(answer))
      }
      return Promise.resolve({
        ok: true,
        summary: "Done.",
        data: answer,
        objects: [],
        warnings: [],
        action: `act_${"3".repeat(32)}`,
        job: `run_${"4".repeat(32)}`,
      })
    },
    cancel: () => undefined,
    forecast: () => Promise.reject(new Error("not used")),
    state: () => Promise.resolve({ state: { state: "connecting" } }),
    listen: (hear) => {
      listeners.add(hear)
      return Promise.resolve(() => listeners.delete(hear))
    },
  }
  const tell = (notice: unknown) => listeners.forEach((hear) => hear(notice))
  return { client: new Client(bridge), requests, listeners, tell }
}

const question: Commands["approval.question"]["output"] = {
  id,
  choice: "once",
  heading: "Change the scope?",
  sentence: "Change it.",
  is_high_risk: false,
  cautions: [],
  facts: [
    { label: "Ends", value: [{ kind: "time", text: 1_800_000_000_000 }] },
  ],
  changes: [
    {
      label: "Included",
      before: null,
      after: [
        { kind: "text", text: "a" },
        { kind: "code", text: "\\u{202e}" },
      ],
      opens: [],
    },
  ],
  contents: [],
  rule: null,
  notes: [],
  pledge: null,
  allow: "Allow",
  refuse: "Refuse",
  ends: 1_800_000_000_000,
  fingerprint: "a".repeat(64),
}

const leftovers = {
  has_settings: true,
  secrets: 2,
  has_authority: false,
  projects: 1,
  projects_folder: "/home/x/Rawbyte",
  projects_folder_is_link: false,
}

describe("questions", () => {
  it("keeps every part and never mixes up a missing and an empty value", async () => {
    const { client, requests } = setup({ "approval.question": question })
    const read = await createApprovalSource(client, project).question(
      id,
      "once"
    )
    expect(read).toEqual({
      ...question,
      facts: [
        { label: "Ends", value: [{ kind: "time", text: "1800000000000" }] },
      ],
    })
    expect(requests[0]).toMatchObject({
      project,
      input: { id, choice: "once" },
    })
  })

  it("asks without a project about the app itself", async () => {
    const { client, requests } = setup({ "approval.question": question })
    await createApprovalSource(client).question(id, "once")
    expect(requests[0]?.project).toBeNull()
  })

  it.each([
    ["conflict", "changed"],
    ["approval_invalid", "ended"],
    ["internal", "failed"],
  ])("reports %s as %s", async (code, kind) => {
    const { client } = setup({ "approval.answer": code })
    const answer = createApprovalSource(client).answer(id, {
      choice: "once",
      fingerprint: question.fingerprint,
    })
    await expect(answer).rejects.toMatchObject({ kind, message: "Because." })
  })
})

describe("removal", () => {
  it("finds the data and promises the settings for later", async () => {
    const { client, requests } = setup({
      "data.find": leftovers,
      "data.remove": {
        left: { ...leftovers, secrets: 0 },
        settings_on_exit: true,
        has_failed: false,
      },
    })
    const source = createRemovalSource(client)
    expect(await source.find()).toMatchObject({ hasSettings: true, secrets: 2 })
    const left = await source.remove(["settings", "secrets"], () => undefined)
    expect(left).toMatchObject({ hasSettings: false, secrets: 0, projects: 1 })
    expect(requests[1]?.input).toEqual({ kinds: ["settings", "secrets"] })
  })

  it.each([
    ["approval_invalid", { kind: "denied" }],
    ["conflict", { name: "EngineError" }],
  ])("reports %s", async (code, expected) => {
    const { client } = setup({ "data.remove": code })
    const answer = createRemovalSource(client).remove(
      ["secrets"],
      () => undefined
    )
    await expect(answer).rejects.toMatchObject(expected)
  })
})

describe("permissions", () => {
  it("shows when a rule ends with its run", async () => {
    const rule = {
      id,
      holder: { kind: "script", name: "a" },
      run: null,
      words: "Send requests.",
      targets: [{ untrusted_content: "https://a.example" }],
      identity: null,
      used: 1,
      limit: 10,
      unit: "requests",
      created: 1,
      until: 2,
    }
    const own = {
      ...rule,
      holder: { kind: "agent" },
      run: `run_${"5".repeat(32)}`,
    }
    const { client } = setup({ "rule.list_allowed": { rules: [rule, own] } })
    const rules = await createPermissionsSource(client, project).rules()
    expect(rules).toMatchObject([
      { holder: { untrusted_content: "a" }, ends: 2, uses: 1, max_uses: 10 },
      { holder: { untrusted_content: "Rawbyte agent" }, ends: null },
    ])
  })

  it("reads again when rules or answers changed, until it ends", async () => {
    const { client, listeners, tell } = setup({})
    const changed = vi.fn()
    const stop = createPermissionsSource(client, project).watch(changed)
    await vi.waitFor(() => expect(listeners.size).toBe(1))
    const topic = (topic: string) => ({ event: { kind: "changed", topic } })
    for (const notice of [
      topic("rules"),
      topic("approvals"),
      topic("traffic"),
      { asking: { ticket: 1, approval: id } },
      { state: { state: "ready" } },
      { event: { kind: "missed", count: 1 } },
    ]) {
      tell(notice)
    }
    expect(changed).toHaveBeenCalledTimes(4)
    stop()
    await vi.waitFor(() => expect(listeners.size).toBe(0))
    tell(topic("rules"))
    expect(changed).toHaveBeenCalledTimes(4)
  })
})
