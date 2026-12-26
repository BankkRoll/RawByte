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
    cancel: () => undefined,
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

describe("stopping a call", () => {
  const never = () => new Promise<unknown>(() => undefined)
  const check = (client: Client, signal: AbortSignal) =>
    client.call("query.check", { text: "" }, { signal })

  it("stops waiting at once and tells the engine", async () => {
    const call = vi.fn<Bridge["call"]>(never)
    const cancel = vi.fn<Bridge["cancel"]>()
    const client = new Client(bridge({ call, cancel }))
    const [first, second] = [new AbortController(), new AbortController()]
    const stopped = check(client, first.signal)
    void check(client, second.signal).catch(() => undefined)
    await vi.waitFor(() => expect(call).toHaveBeenCalledTimes(2))
    const tickets = call.mock.calls.map(([request]) => request.ticket)
    expect(new Set(tickets).size).toBe(2)
    first.abort(new Error("not needed"))
    await expect(stopped).rejects.toThrow("not needed")
    expect(cancel.mock.calls).toEqual([[tickets[0]]])
  })

  it("sends nothing when it was stopped before", async () => {
    const call = vi.fn<Bridge["call"]>(never)
    const client = new Client(bridge({ call }))
    await expect(
      check(client, AbortSignal.abort(new Error("too late")))
    ).rejects.toThrow("too late")
    expect(call).not.toHaveBeenCalled()
  })

  it("still waits for the answer after a gentle stop", async () => {
    let answer: (value: unknown) => void = () => undefined
    const call = vi.fn<Bridge["call"]>(
      () => new Promise((resolve) => (answer = resolve))
    )
    const cancel = vi.fn<Bridge["cancel"]>()
    const client = new Client(bridge({ call, cancel }))
    const controller = new AbortController()
    const options = { stop: controller.signal }
    const result = client.call("query.check", { text: "" }, options)
    await vi.waitFor(() => expect(call).toHaveBeenCalledTimes(1))
    controller.abort()
    expect(cancel.mock.calls).toEqual([[call.mock.calls[0]?.[0].ticket]])
    answer(reply)
    expect((await result).data).toEqual(reply.data)

    const late = { stop: AbortSignal.abort(new Error("too late")) }
    await expect(
      client.call("query.check", { text: "" }, late)
    ).rejects.toThrow("too late")
    expect(call).toHaveBeenCalledTimes(1)
  })

  it("cancels nothing after the answer arrived", async () => {
    const cancel = vi.fn<Bridge["cancel"]>()
    const controller = new AbortController()
    const client = new Client(bridge({ cancel }))
    await check(client, controller.signal)
    controller.abort()
    expect(cancel).not.toHaveBeenCalled()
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

describe("a call that asks the person", () => {
  const question = (number: number) => `apr_${String(number).repeat(32)}`

  function asking() {
    const listeners = new Set<(notice: unknown) => void>()
    const call = vi.fn<Bridge["call"]>()
    const finish = new Promise<unknown>((resolve) => {
      call.mockImplementation(() => {
        setTimeout(() => {
          const own = call.mock.calls[0]?.[0].ticket
          const tell = (ticket: unknown, approval: unknown) => {
            for (const hear of listeners) hear({ asking: { ticket, approval } })
          }
          tell(own, question(1))
          tell(-1, question(2))
          tell(own, 7)
          for (const hear of listeners) hear({ leaving: { running: 1 } })
          tell(own, question(3))
          resolve(reply)
        })
        return finish
      })
    })
    const listen: Bridge["listen"] = (hear) => {
      listeners.add(hear)
      return Promise.resolve(() => listeners.delete(hear))
    }
    return { client: new Client(bridge({ call, listen })), listeners, call }
  }

  it("hears its own questions only, also a renewed one", async () => {
    const { client, listeners } = asking()
    const asked: string[] = []
    const onAsked = (id: string) => asked.push(id)
    await client.call("query.check", { text: "" }, { onAsked })
    expect(asked).toEqual([question(1), question(3)])
    expect(listeners.size).toBe(0)
  })

  it("sends nothing when it is stopped while it starts to listen", async () => {
    const { client, listeners, call } = asking()
    const controller = new AbortController()
    const options = { signal: controller.signal, onAsked: () => undefined }
    const answer = client.call("query.check", { text: "" }, options)
    controller.abort(new Error("not needed"))
    await expect(answer).rejects.toThrow("not needed")
    expect(call).not.toHaveBeenCalled()
    expect(listeners.size).toBe(0)
  })
})
