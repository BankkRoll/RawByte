import { describe, expect, it, vi } from "vitest"

import { Client, EngineError, type Bridge, type Notice } from "./index.ts"

const project = `prj_${"1".repeat(32)}` as const

const reply = {
  ok: true,
  summary: "The query is valid.",
  data: { normalized: "", problems: [] },
  objects: [],
  warnings: [],
  action: `act_${"2".repeat(32)}`,
  job: `run_${"3".repeat(32)}`,
}

const stopped = {
  code: "stopped",
  reason: "Traffic is stopped.",
  sent: "nothing",
  retry: "pointless",
  next: null,
}

function bridge(changes: Partial<Bridge> = {}): Bridge {
  return {
    call: () => Promise.resolve(reply),
    forecast: () => Promise.reject(new Error("not used")),
    state: () => Promise.resolve({ state: { state: "ready" } }),
    listen: () => Promise.resolve(() => undefined),
    ...changes,
  }
}

async function errorOf(answer: () => Promise<unknown>): Promise<EngineError> {
  const client = new Client(bridge({ call: answer }))
  const error: unknown = await client
    .call("query.check", { text: "" })
    .catch((error: unknown) => error)
  if (!(error instanceof EngineError)) throw new Error("the call succeeded")
  return error
}

describe("call", () => {
  it("sends only what the backend accepts and returns the checked answer", async () => {
    const call = vi.fn<Bridge["call"]>(() => Promise.resolve(reply))
    const client = new Client(bridge({ call }))
    const result = await client.call(
      "query.check",
      { text: "status:200" },
      { project }
    )
    expect(result.data.problems).toEqual([])
    expect(call).toHaveBeenCalledWith({
      command: "query.check",
      input: { text: "status:200" },
      project,
      operation: null,
    })
  })

  it("passes on the engine's error", async () => {
    // The backend rejects with plain data and not with an Error object.
    const reject = async () => {
      await Promise.resolve()
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      throw stopped
    }
    const error = await errorOf(reject)
    expect(error.details).toEqual(stopped)
    expect(error.message).toBe("Traffic is stopped.")
  })

  it.each([
    ["nothing", null],
    ["a missing field", { ...reply, job: undefined }],
    ["a field that nobody knows", { ...reply, more: 1 }],
    ["an identifier of another kind", { ...reply, action: reply.job }],
    ["the wrong output", { ...reply, data: { projects: [] } }],
    [
      "output of the wrong type",
      { ...reply, data: { normalized: "", problems: "none" } },
    ],
  ])("refuses an answer with %s", async (_, answer) => {
    const error = await errorOf(() => Promise.resolve(answer))
    expect(error.details.code).toBe("internal")
    expect(error.details.retry).toBe("unsafe")
  })

  it("does not show an error that it cannot read", async () => {
    const error = await errorOf(() => Promise.reject(new Error("raw text")))
    expect(error.message).not.toContain("raw text")
    expect(error.details.code).toBe("internal")
  })
})

describe("watch", () => {
  it("starts with the current state", async () => {
    const heard: Notice[] = []
    await new Client(bridge()).watch((notice) => heard.push(notice))
    expect(heard).toEqual([{ state: { state: "ready" } }])
  })

  it("never replaces news with an older state", async () => {
    const heard: Notice[] = []
    let hear: (notice: unknown) => void = () => undefined
    const client = new Client(
      bridge({
        listen: (listener) => {
          hear = listener
          return Promise.resolve(() => undefined)
        },
        state: () => {
          hear({ state: { state: "closed" } })
          return Promise.resolve({ state: { state: "ready" } })
        },
      })
    )
    await client.watch((notice) => heard.push(notice))
    expect(heard).toEqual([{ state: { state: "closed" } }])
  })

  it("asks for a reload when a notice cannot be read", async () => {
    const heard: Notice[] = []
    const client = new Client(
      bridge({ state: () => Promise.resolve({ event: { kind: "new" } }) })
    )
    await client.watch((notice) => heard.push(notice))
    expect(heard).toEqual([{ event: { kind: "missed", count: 1 } }])
  })
})
