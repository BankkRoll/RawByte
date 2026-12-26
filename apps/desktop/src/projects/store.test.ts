import { describe, expect, it, vi } from "vitest"

import { createMemoryProjects } from "@/gallery/projects/memory-projects"

import { rowsOf } from "./project-home"
import type { NamedProject } from "./source"
import { ProjectsStore } from "./store"

async function started(options?: Parameters<typeof createMemoryProjects>[0]) {
  const source = createMemoryProjects(options)
  const store = new ProjectsStore(source)
  store.start()
  await vi.waitFor(() => expect(store.get().phase).toBe("ready"))
  const [first, second] = store.get().lists?.present ?? []
  if (!first || !second) throw new Error("the lab has two projects")
  return { source, store, first, second }
}

const openIds = (store: ProjectsStore) => {
  const seen: (NamedProject["id"] | null)[] = []
  store.subscribe(() => {
    const id = store.get().open?.id ?? null
    if (seen.at(-1) !== id) seen.push(id)
  })
  return seen
}

describe("ProjectsStore", () => {
  it("shows neither project while it switches", async () => {
    const { source, store, first, second } = await started()
    expect(store.get().open?.id).toBe(first.id)
    const seen = openIds(store)
    expect(await store.open(second)).toBe(true)
    expect(seen).toEqual([first.id, null, second.id])
    expect(source.changes).toEqual([
      `close ${first.name}`,
      `open ${second.name}`,
    ])
  })

  it("opens nothing else when the open project cannot be closed", async () => {
    const { source, store, first, second } = await started()
    source.fail("close", { reason: "The disk is full.", next: "Free space." })
    expect(await store.open(second)).toBe(false)
    expect(source.changes).toEqual([])
    expect(store.get()).toMatchObject({
      open: { id: first.id },
      notice: { kind: "failed", change: "open", next: "Free space." },
    })
  })

  it("refuses a second change while one runs", async () => {
    const { source, store, first, second } = await started()
    const release = source.hold()
    const opening = store.open(second)
    await expect(store.rename(first, "x")).rejects.toThrow("still runs")
    expect(await store.move("archive", second)).toBe(false)
    expect(store.get().work).toMatchObject({ change: "open" })
    release()
    expect(await opening).toBe(true)
    expect(store.get().work).toBeNull()
  })

  it("keeps the project on screen when the engine starts again", async () => {
    const { source, store, first } = await started()
    const seen = openIds(store)
    const returned = vi.fn()
    store.onReturn(returned)
    source.restart()
    await vi.waitFor(() => expect(returned).toHaveBeenCalledTimes(1))
    expect(seen).toEqual([first.id])
    expect(source.changes).toEqual([`open ${first.name}`])
  })

  it("says why the project could not be opened again", async () => {
    const { source, store } = await started()
    const returned = vi.fn()
    store.onReturn(returned)
    source.fail("open", { reason: "The project is damaged.", next: null })
    source.restart()
    await vi.waitFor(() => expect(store.get().notice).not.toBeNull())
    await vi.waitFor(() => expect(store.get().open).toBeNull())
    expect(store.get().notice).toMatchObject({
      kind: "failed",
      reason: "The project is damaged.",
    })
    expect(returned).not.toHaveBeenCalled()
  })

  it("ends a change only when its result is shown", async () => {
    const { source, store, first } = await started()
    // The engine tells about the change while the store already reads again.
    let hasTold = false
    store.subscribe(() => {
      if (store.get().work || hasTold) return
      hasTold = true
      queueMicrotask(() => source.tell({ kind: "changed" }))
    })
    await store.rename(first, "New name")
    expect(hasTold).toBe(true)
    expect(store.get().open?.name).toBe("New name")
  })

  it("tells when somebody else closed the project", async () => {
    const { source, store, first } = await started()
    await source.close(first.id)
    source.tell({ kind: "changed" })
    await vi.waitFor(() =>
      expect(store.get().notice).toEqual({ kind: "lost", name: first.name })
    )
  })

  it("keeps the last lists while the engine is away", async () => {
    const { source, store, first } = await started()
    source.tell({ kind: "offline", reason: "It does not start." })
    expect(store.get()).toMatchObject({
      phase: "offline",
      problem: { reason: "It does not start." },
      open: { id: first.id },
    })
    expect(store.get().lists?.present).toHaveLength(3)
  })

  it("drops an answer that came too late", async () => {
    const { source, store } = await started()
    const release = source.hold()
    const reading = store.read()
    source.tell({ kind: "offline", reason: "Gone." })
    release()
    await reading
    expect(store.get().phase).toBe("offline")
  })
})

describe("rowsOf", () => {
  it("keeps an open project in the list when its folder is gone", async () => {
    const { source, store, first } = await started()
    source.loseFolder()
    await store.read()
    const { lists } = store.get()
    if (!lists) throw new Error("no lists")
    const [row] = rowsOf(lists, "present", "")
    expect(row).toMatchObject({ kind: "project", key: first.id })
    expect(row).not.toHaveProperty("project.created")
    expect(rowsOf(lists, "archived", "")).toHaveLength(1)
    expect(rowsOf(lists, "deleted", "")).toHaveLength(1)
    expect(rowsOf(lists, "present", "BROKEN")).toMatchObject([
      { kind: "unusable" },
    ])
  })
})
