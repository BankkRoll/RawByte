import { afterEach, describe, expect, it, vi } from "vitest"

import {
  createMemorySource,
  type MemorySource,
} from "@/gallery/traffic/memory-source"

import type { TrafficSort, TrafficSource } from "./source.ts"
import { PAGE_ROWS, TrafficList } from "./traffic-list.ts"

const lists: TrafficList[] = []
afterEach(() => {
  lists.splice(0).forEach((list) => list.dispose())
})

async function open(
  source: TrafficSource,
  query = "",
  sort: TrafficSort | null = null
) {
  const list = new TrafficList(source, query, sort)
  lists.push(list)
  list.start()
  await vi.waitFor(() => expect(list.getState().status).toBe("ready"))
  return list
}

const idsAt = (list: TrafficList, first: number, count: number) =>
  Array.from({ length: count }, (_, index) => list.rowAt(first + index)?.id)

async function shown(list: TrafficList, first: number, count = 30) {
  list.want(first, first + count)
  // The default pause of 50 ms would be most of the time of a test that reads many pages.
  await vi.waitFor(
    () => expect(idsAt(list, first, count)).not.toContain(undefined),
    { interval: 2 }
  )
  return idsAt(list, first, count)
}

describe("pages", () => {
  it("reaches any place of a million rows", async () => {
    const list = await open(createMemorySource({ count: 1_000_000 }))
    expect(list.getState()).toMatchObject({
      count: 1_000_000,
      isCountExact: true,
    })
    const middle = await shown(list, 654_321)
    expect(list.indexOf(middle[0] ?? "exc_x")).toBe(654_321)
    const last = await shown(list, 999_970)
    expect(new Set([...middle, ...last]).size).toBe(60)
    expect(list.rowAt(1_000_000)).toBeUndefined()
  })

  it("grows page by page when the source cannot count", async () => {
    const list = await open(createMemorySource({ count: 450, hasTotal: false }))
    expect(list.getState()).toMatchObject({ count: 400, isCountExact: false })
    await shown(list, 200)
    expect(list.getState().count).toBe(600)
    await shown(list, 400)
    expect(list.getState()).toMatchObject({ count: 450, isCountExact: true })
    const all = idsAt(list, 0, 450)
    expect(new Set(all).size).toBe(450)
  })

  it("keeps few pages in memory and reads forgotten ones again", async () => {
    const list = await open(createMemorySource({ count: 100_000 }))
    const start = await shown(list, 200)
    for (let page = 2; page < 80; page += 1) await shown(list, page * PAGE_ROWS)
    expect(list.rowAt(200)).toBeUndefined()
    expect(await shown(list, 200)).toEqual(start)
  })

  it("collects a slow search in parts", async () => {
    const list = await open(
      createMemorySource({ count: 300_000 }),
      "path:/health/29"
    )
    await vi.waitFor(() => expect(list.getState().isSearching).toBe(false))
    const rows = idsAt(list, 0, PAGE_ROWS)
    expect(new Set(rows).size).toBe(PAGE_ROWS)
  })

  it("reports a failure and recovers", async () => {
    const source = createMemorySource({ count: 1_000 })
    let isBroken = true
    const list = new TrafficList(
      {
        ...source,
        search: (request, signal) =>
          isBroken
            ? Promise.reject(new Error("The project is closed."))
            : source.search(request, signal),
      },
      ""
    )
    lists.push(list)
    list.start()
    await vi.waitFor(() =>
      expect(list.getState()).toMatchObject({
        status: "failed",
        error: "The project is closed.",
      })
    )
    isBroken = false
    await list.reload()
    expect(list.getState()).toMatchObject({ status: "ready", error: null })
  })

  it("collects the rows of a range across pages", async () => {
    const list = await open(createMemorySource({ count: 5_000 }))
    const rows = await list.rowsBetween(150, 1_250, 10_000)
    expect(rows).toHaveLength(1_101)
    expect(await list.rowsBetween(0, 4_999, 300)).toHaveLength(300)
  })
})

describe("live traffic", () => {
  const settle = () => new Promise((resolve) => setTimeout(resolve, 600))
  let source: MemorySource

  it("shows new rows at once while the top is in view", async () => {
    source = createMemorySource({ count: 1_000 })
    const list = await open(source)
    const before = await shown(list, 0)
    source.arrive(3)
    await vi.waitFor(() => expect(list.getState().count).toBe(1_003))
    expect(idsAt(list, 3, 30)).toEqual(before)
    expect(list.getState().waiting).toBeNull()
  })

  it("moves nothing while the person reads further down", async () => {
    source = createMemorySource({ count: 1_000 })
    const list = await open(source)
    list.setAtTop(false)
    const before = await shown(list, 400)
    source.arrive(42)
    await vi.waitFor(() =>
      expect(list.getState().waiting).toEqual({ count: 42, isMore: false })
    )
    expect(list.getState().count).toBe(1_000)
    expect(idsAt(list, 400, 30)).toEqual(before)
    await list.showNew()
    expect(list.getState()).toMatchObject({ count: 1_042, waiting: null })
    expect(idsAt(list, 442, 30)).toEqual(before)
  })

  it("takes in nothing while paused, and counts large numbers", async () => {
    source = createMemorySource({ count: 1_000 })
    const list = await open(source)
    list.setPaused(true)
    source.arrive(5_000)
    await vi.waitFor(() =>
      expect(list.getState().waiting).toEqual({ count: 5_000, isMore: false })
    )
    expect(list.getState().count).toBe(1_000)
    list.setPaused(false)
    await vi.waitFor(() => expect(list.getState().count).toBe(6_000))
  })

  it("says that there are more when the source cannot count", async () => {
    source = createMemorySource({ count: 1_000, hasTotal: false })
    const list = await open(source)
    list.setPaused(true)
    source.arrive(5_000)
    await vi.waitFor(() =>
      expect(list.getState().waiting).toEqual({ count: 200, isMore: true })
    )
  })

  it("never inserts rows into another order", async () => {
    source = createMemorySource({ count: 1_000 })
    const list = await open(source, "", {
      field: "response.size",
      descending: true,
    })
    const before = await shown(list, 0)
    source.arrive(7)
    await vi.waitFor(() =>
      expect(list.getState().waiting).toEqual({ count: 7, isMore: false })
    )
    expect(idsAt(list, 0, 30)).toEqual(before)
    await list.showNew()
    expect(list.getState().count).toBe(1_007)
  })

  it("updates marks in place", async () => {
    source = createMemorySource({ count: 1_000 })
    const list = await open(source)
    const [id] = await shown(list, 300)
    if (!id) throw new Error("no row")
    await source.annotate({ exchanges: [id], color: "red", add_tags: ["x"] })
    await vi.waitFor(() =>
      expect(list.rowAt(300)).toMatchObject({ color: "red", tags: ["x"] })
    )
    expect(list.getState().waiting).toBeNull()
  })

  it("fills an empty list when traffic starts", async () => {
    source = createMemorySource({ count: 0 })
    const list = await open(source)
    expect(list.getState().count).toBe(0)
    source.arrive(2)
    await vi.waitFor(() => expect(list.getState().count).toBe(2))
  })

  it("stops with its screen", async () => {
    source = createMemorySource({ count: 10 })
    const search = vi.spyOn(source, "search")
    const list = await open(source)
    list.dispose()
    const calls = search.mock.calls.length
    source.arrive(1)
    await settle()
    expect(search.mock.calls).toHaveLength(calls)
  })
})

it("still has its first rows after the person has seen far more than it keeps", async () => {
  const source = createMemorySource({ count: 40_000 })
  const list = await open(source)
  const first = idsAt(list, 0, PAGE_ROWS)
  list.setAtTop(false)
  for (let page = 1; page < 70; page += 1) {
    await list.rowsBetween(page * PAGE_ROWS, page * PAGE_ROWS, 1)
  }
  source.arrive(5)
  list.want(0, 40)
  expect(idsAt(list, 0, PAGE_ROWS)).toEqual(first)
  expect(list.rowAt(2 * PAGE_ROWS)).toBeUndefined()
})
