import {
  type CommandName,
  EngineError,
  type ErrorCode,
  type Notice,
  type ProjectId,
} from "@rawbyte/protocol"
import { describe, expect, it, vi } from "vitest"

import type { ProjectNews } from "@/projects/source"

import { type Caller, ProjectClient } from "./project-client"
import { createProjectsSource } from "./projects-source"

const SHOP = "prj_00000000000000000001" as ProjectId
const BANK = "prj_00000000000000000002" as ProjectId

/** A client whose answers a test decides. */
function fakeClient(answer: (command: CommandName, input: unknown) => unknown) {
  const listeners = new Set<(notice: Notice) => void>()
  const stopped = vi.fn()
  const client = {
    call: async (command: CommandName, input: unknown) => ({
      data: await answer(command, input),
      warnings: ["Read this."],
    }),
    watch: (hear: (notice: Notice) => void) => {
      listeners.add(hear)
      return Promise.resolve(() => {
        stopped()
        listeners.delete(hear)
      })
    },
  } as unknown as Caller
  const tell = (notice: unknown) =>
    listeners.forEach((hear) => hear(notice as Notice))
  return { client, tell, stopped }
}

const refusal = (code: ErrorCode, next: string | null) =>
  new EngineError({
    code,
    reason: "It was refused.",
    next,
    retry: "safe",
    sent: "nothing",
  })

describe("createProjectsSource", () => {
  it("puts the lists together and takes the open project from the status", async () => {
    const row = { id: SHOP, name: "Shop", created: "c", archived: null }
    const gone = { folder: "Old", reason: "Damaged.", next: null }
    const { client } = fakeClient((command, input) => {
      if (command === "engine.status") {
        return { project: { id: BANK, name: "Bank" } }
      }
      return (input as { deleted?: boolean }).deleted
        ? { projects: [], unusable: [gone] }
        : { projects: [{ ...row, open: false }], unusable: [] }
    })
    expect(await createProjectsSource(client).list()).toEqual({
      present: [row],
      deleted: [],
      unusable: [gone],
      open: { id: BANK, name: "Bank" },
    })
  })

  it("hands on what the person should know after opening", async () => {
    const { client } = fakeClient(() => ({}))
    expect(await createProjectsSource(client).open(SHOP)).toEqual([
      "Read this.",
    ])
  })

  it("keeps the reason and the next step, and tells a no from a failure", async () => {
    let error: unknown = refusal("conflict", "Close it there.")
    const { client } = fakeClient(() => Promise.reject(error as Error))
    const source = createProjectsSource(client)
    await expect(source.open(SHOP)).rejects.toMatchObject({
      message: "It was refused.",
      next: "Close it there.",
      isDenied: false,
    })
    error = refusal("approval_invalid", null)
    await expect(
      source.erase({ id: SHOP, name: "Shop" }, vi.fn())
    ).rejects.toMatchObject({ isDenied: true })
    error = new TypeError("a bug")
    await expect(source.close(SHOP)).rejects.toBe(error)
  })

  it("turns notices into news, and stays silent after the end", async () => {
    const { client, tell, stopped } = fakeClient(() => ({}))
    const news: ProjectNews[] = []
    const stop = createProjectsSource(client).watch((one) => news.push(one))
    tell({ state: { state: "connecting" } })
    tell({ state: { state: "ready" } })
    tell({ state: { state: "failed", reason: "No program." } })
    tell({ state: { state: "closed" } })
    tell({ event: { kind: "changed", topic: "projects" } })
    tell({ event: { kind: "changed", topic: "traffic" } })
    tell({ event: { kind: "missed" } })
    expect(news).toEqual([
      { kind: "offline", reason: null },
      { kind: "connected" },
      { kind: "offline", reason: "No program." },
      { kind: "offline", reason: "The engine was closed." },
      { kind: "changed" },
      { kind: "changed" },
    ])
    stop()
    tell({ state: { state: "ready" } })
    expect(news).toHaveLength(6)
    await vi.waitFor(() => expect(stopped).toHaveBeenCalledTimes(1))
  })
})

describe("ProjectClient", () => {
  function opened(answer: () => unknown) {
    const fake = fakeClient(answer)
    let open: { id: ProjectId; name: string } | null = {
      id: SHOP,
      name: "Shop",
    }
    let closing = Promise.resolve()
    const returns = new Set<() => void>()
    const store = {
      get: () => ({ open }),
      whenClosed: () => closing,
      onReturn: (listener: () => void) => {
        returns.add(listener)
        return () => returns.delete(listener)
      },
    } as unknown as ConstructorParameters<typeof ProjectClient>[1]
    return {
      ...fake,
      caller: new ProjectClient(fake.client, store, SHOP),
      switchTo: (id: ProjectId) => (open = { id, name: "Bank" }),
      close: (closed: Promise<void>) => (closing = closed),
      comeBack: () => returns.forEach((listener) => listener()),
      returns,
    }
  }
  const later = () => new Promise((resolve) => setTimeout(resolve, 5))

  it.each([
    ["an answer", () => Promise.resolve({})],
    ["an error", () => Promise.reject(new Error("late"))],
  ])("drops %s that comes after the switch", async (_, finish) => {
    let answer: () => void = () => undefined
    const gate = new Promise<void>((resolve) => (answer = resolve))
    const { caller, switchTo } = opened(() => gate.then(finish))
    const settled = vi.fn()
    caller.call("engine.status", {}).then(settled, settled)
    switchTo(BANK)
    answer()
    await later()
    expect(settled).not.toHaveBeenCalled()
  })

  it("shows no failure that comes from closing the project", async () => {
    const { caller, close, switchTo } = opened(() =>
      Promise.reject(new Error("stopped"))
    )
    const settled = vi.fn()
    let finish: () => void = () => undefined
    void close(new Promise<void>((resolve) => (finish = resolve)))
    caller.call("engine.status", {}).then(settled, settled)
    await later()
    expect(settled).not.toHaveBeenCalled()
    switchTo(BANK)
    finish()
    await later()
    expect(settled).not.toHaveBeenCalled()
  })

  it("does not even ask for a project that is no longer open", async () => {
    const answer = vi.fn()
    const { caller, switchTo } = opened(answer)
    switchTo(BANK)
    void caller.call("engine.status", {})
    await later()
    expect(answer).not.toHaveBeenCalled()
  })

  it("says ready only when the project can be read", async () => {
    const { caller, tell, comeBack, switchTo, returns } = opened(() => ({}))
    const heard = vi.fn()
    const stop = await caller.watch(heard)
    expect(heard).toHaveBeenCalledTimes(1)
    tell({ state: { state: "ready" } })
    expect(heard).toHaveBeenCalledTimes(1)
    comeBack()
    expect(heard).toHaveBeenCalledTimes(2)
    tell({ event: { kind: "changed", topic: "traffic" } })
    expect(heard).toHaveBeenCalledTimes(3)
    switchTo(BANK)
    tell({ event: { kind: "changed", topic: "traffic" } })
    expect(heard).toHaveBeenCalledTimes(3)
    stop()
    expect(returns.size).toBe(0)
  })
})
