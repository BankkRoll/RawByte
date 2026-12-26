/** The project screens' store against a real engine. See `testing/real-engine.ts` for how to run it. */
import { mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { type ApprovalId, Client, type Notice } from "@rawbyte/protocol"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import { ProjectsStore } from "@/projects/store"

import { ProjectClient } from "./project-client"
import { createProjectsSource } from "./projects-source"
import {
  hasEngine,
  type RunningEngine,
  startEngine,
  untilReady,
} from "./testing/real-engine"
import { createTrafficSource } from "./traffic-source"

const LONG = 60_000

describe.skipIf(!hasEngine)("projects with a real engine", () => {
  let folder: string
  let running: RunningEngine[]
  let stores: ProjectsStore[]

  beforeEach(async () => {
    folder = await mkdtemp(join(tmpdir(), "rawbyte-"))
    running = []
    stores = []
  })
  afterEach(async () => {
    for (const store of stores) store.dispose()
    for (const engine of running) await engine.stop()
    await rm(folder, { recursive: true, force: true, maxRetries: 5 })
  }, LONG)

  /** Starts an engine and what the window has of it. */
  async function start(options: { data?: string; count?: number } = {}) {
    const engine = await startEngine({
      folder: join(folder, options.data ?? "data"),
      count: options.count ?? 0,
      projects: join(folder, "projects"),
    })
    running.push(engine)
    const client = new Client(engine.bridge)
    await untilReady(client)
    const store = new ProjectsStore(createProjectsSource(client))
    stores.push(store)
    store.start()
    await vi.waitFor(() => expect(store.get().phase).toBe("ready"))
    return { engine, client, store }
  }
  async function stop(engine: RunningEngine) {
    running = running.filter((other) => other !== engine)
    await engine.stop()
  }
  const names = (store: ProjectsStore) =>
    store.get().lists?.present.map(({ name }) => name)
  const openOf = (store: ProjectsStore) => {
    const { open } = store.get()
    if (!open) throw new Error("no project is open")
    return open
  }

  it(
    "creates, opens and closes a project, and finds it after a restart",
    async () => {
      const first = await start()
      expect(first.store.get()).toMatchObject({ open: null })
      expect(names(first.store)).toEqual([])
      expect(await first.store.create("Shop")).toBe(true)
      const { id } = openOf(first.store)
      expect(first.store.get().notice).toMatchObject({
        kind: "done",
        change: "open",
      })
      expect(await first.store.source.summary(id)).toMatchObject({
        exchanges: 0,
        isStopped: false,
      })
      const caller = new ProjectClient(first.client, first.store, id)
      const traffic = createTrafficSource(caller, id)
      const page = await traffic.search(
        { query: "", sort: null, cursor: null, skip: 0, limit: 10 },
        new AbortController().signal
      )
      expect(page.rows).toEqual([])
      expect(await first.store.close({ id, name: "Shop" })).toBe(true)
      expect(first.store.get().open).toBeNull()
      first.store.dispose()
      await stop(first.engine)

      const second = await start()
      expect(names(second.store)).toEqual(["Shop"])
      expect(await second.store.open({ id, name: "Shop" })).toBe(true)
      expect(openOf(second.store).id).toBe(id)
    },
    LONG
  )

  it(
    "opens the same project again after a crash, and only then reads",
    async () => {
      const { engine, client, store } = await start({ count: 3 })
      const project = store.get().lists?.present[0]
      if (!project) throw new Error("no project")
      await store.open(project)
      const caller = new ProjectClient(client, store, project.id)
      const heard: (string | null)[] = []
      const traffic = createTrafficSource(caller, project.id)
      await caller.watch((notice: Notice) => {
        if (!("state" in notice) || notice.state.state !== "ready") return
        heard.push(store.get().open?.name ?? null)
      })
      expect(heard).toEqual(["Sample"])
      const seen: (string | null)[] = []
      store.subscribe(() => seen.push(store.get().open?.name ?? null))

      engine.crash()
      await vi.waitFor(() => expect(heard).toHaveLength(2), LONG)
      // The screens never lost the project, and nobody had to do anything.
      expect(new Set(seen)).toEqual(new Set(["Sample"]))
      const { data } = await client.call("engine.status", {})
      expect(data.project?.id).toBe(project.id)
      const page = await traffic.search(
        { query: "", sort: null, cursor: null, skip: 0, limit: 10 },
        new AbortController().signal
      )
      expect(page.rows).toHaveLength(3)

      // When its folder is gone meanwhile, the person learns why it is closed.
      await store.close(project)
      await store.open(project)
      const file = await holdProject(project.name)
      engine.crash()
      await vi.waitFor(
        () => expect(store.get().notice?.kind).toBe("failed"),
        LONG
      )
      expect(store.get().open).toBeNull()
      await stop(file)
    },
    2 * LONG
  )

  /** Lets a second engine open the project as soon as the first one has crashed. */
  async function holdProject(name: string): Promise<RunningEngine> {
    const other = await start({ data: "other" })
    const project = other.store
      .get()
      .lists?.present.find((one) => one.name === name)
    if (!project) throw new Error("no project")
    void (async () => {
      while (
        running.includes(other.engine) &&
        !(await other.store.open(project))
      ) {
        await new Promise((resolve) => setTimeout(resolve, 5))
      }
    })()
    return other.engine
  }

  it(
    "says why a project of another engine, a damaged or a newer one is not opened",
    async () => {
      const first = await start()
      await first.store.create("Shared")
      const shared = openOf(first.store)
      const second = await start({ data: "other" })
      expect(await second.store.open(shared)).toBe(false)
      expect(second.store.get().notice).toMatchObject({
        kind: "failed",
        reason: "The project is open in another engine.",
        next: expect.stringContaining("Close the other Rawbyte") as string,
      })
      expect(await first.store.close(shared)).toBe(true)
      expect(await second.store.open(shared)).toBe(true)
      await second.store.close(shared)

      const place = join(folder, "projects", "Shared")
      const files = await readdir(place)
      const database = files.find((file) => file.endsWith(".db"))
      const manifest = files.find((file) => file.endsWith(".json"))
      if (!database || !manifest) throw new Error(files.join())
      await writeFile(join(place, database), "this is no database")
      expect(await first.store.open(shared)).toBe(false)
      expect(first.store.get()).toMatchObject({
        open: null,
        notice: { kind: "failed", change: "open" },
      })
      expect(first.store.get().notice).toHaveProperty(
        "next",
        expect.stringContaining("backup")
      )
      const described = JSON.parse(
        await readFile(join(place, manifest), "utf8")
      ) as object
      for (const [content, next] of [
        [{ ...described, format: 999 }, "Update Rawbyte."],
        [{}, "backup"],
      ] as const) {
        await writeFile(join(place, manifest), JSON.stringify(content))
        await first.store.read()
        expect(names(first.store)).toEqual([])
        expect(first.store.get().lists?.unusable).toMatchObject([
          {
            folder: "Shared",
            next: expect.stringContaining(next) as string,
          },
        ])
      }
    },
    LONG
  )

  it(
    "lets no reply of the old project through after a switch",
    async () => {
      const { client, store } = await start({ count: 400 })
      const sample = store.get().lists?.present[0]
      if (!sample) throw new Error("no project")
      await store.open(sample)
      const caller = new ProjectClient(client, store, sample.id)
      const traffic = createTrafficSource(caller, sample.id)
      const heard = vi.fn()
      traffic.watch(heard)
      await vi.waitFor(() => expect(heard).toHaveBeenCalled())
      const { signal } = new AbortController()
      const [row] = (
        await traffic.search(
          {
            query: "",
            sort: { field: "time", descending: false },
            cursor: null,
            skip: 0,
            limit: 1,
          },
          signal
        )
      ).rows
      if (!row) throw new Error("no rows")

      const settled = vi.fn()
      const slow = {
        id: row.id,
        side: "request",
        decoded: false,
        pattern: "a.*?b|a",
        is_regex: true,
        match_case: true,
        limit: 10_000,
      } as const
      traffic.find(slow, signal).then(settled, settled)
      heard.mockClear()
      expect(await store.create("Next")).toBe(true)
      expect(openOf(store).name).toBe("Next")
      traffic
        .search(
          { query: "", sort: null, cursor: null, skip: 0, limit: 1 },
          signal
        )
        .then(settled, settled)
      // The engine has stopped the search by now, and its reply had to be dropped.
      await client.call("project.list", {})
      await new Promise((resolve) => setTimeout(resolve, 500))
      expect(settled).not.toHaveBeenCalled()
      expect(heard).not.toHaveBeenCalled()
    },
    LONG
  )

  it(
    "archives, deletes, restores and deletes for good only after a yes",
    async () => {
      const { store } = await start()
      await store.create("One")
      const one = openOf(store)
      await expect(store.rename(one, "a\u0007b")).rejects.toMatchObject({
        message: expect.stringContaining("control character") as string,
        next: "Choose another name.",
      })
      await store.rename(one, "Two")
      const two = { ...one, name: "Two" }
      expect(openOf(store)).toEqual(two)
      await store.duplicate(two, "Copy")
      expect(names(store)?.toSorted()).toEqual(["Copy", "Two"])

      expect(await store.move("archive", two)).toBe(true)
      expect(store.get().open).toBeNull()
      expect(await store.open(two)).toBe(false)
      expect(await store.move("unarchive", two)).toBe(true)
      expect(await store.move("remove", two)).toBe(true)
      expect(await store.move("restore", two)).toBe(true)
      expect(await store.move("remove", two)).toBe(true)

      const wrong = vi.fn()
      await expect(store.erase({ ...two, name: "two" }, wrong)).rejects.toThrow(
        "The name does not match"
      )
      expect(wrong).not.toHaveBeenCalled()

      const { approvals } = store.source
      const asked = (answer: (id: ApprovalId) => Promise<void>) =>
        store.erase(two, (id) => void answer(id))
      await expect(
        asked((id) => approvals.answer(id, { choice: "deny", message: null }))
      ).rejects.toMatchObject({ isDenied: true })
      expect(store.get().lists?.deleted).toHaveLength(1)
      await asked(async (id) => {
        const question = await approvals.question(id, "once")
        expect(question.rule).toBeNull()
        const { fingerprint } = question
        await approvals.answer(id, { choice: "once", fingerprint })
      })
      expect(store.get().lists?.deleted).toEqual([])
      expect(names(store)).toEqual(["Copy"])
    },
    LONG
  )
})
