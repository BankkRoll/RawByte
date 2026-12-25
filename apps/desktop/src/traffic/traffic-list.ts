/**
 * The rows of one query, loaded as they are needed.
 *
 * Responsibilities: turn row numbers into pages of the source, forget pages that are far away, and
 * take in new traffic without moving what the person looks at. New rows join the list only while its
 * top is in view and live updates are on. Otherwise they are counted and wait.
 */
import type {
  ExchangeId,
  SearchPage,
  TrafficRow,
  TrafficSort,
  TrafficSource,
} from "./source.ts"

/** Rows in one page. */
export const PAGE_ROWS = 200
/** Pages kept in memory. */
const MAX_PAGES = 60
/** Searches at the same time. */
const MAX_SEARCHES = 3
/** New rows kept in front of the first page before the list starts again. */
const MAX_FRONT_ROWS = 5_000
/** Shortest time between two looks for new traffic, in milliseconds. */
const LIVE_INTERVAL = 250

const NEWEST: TrafficSort = { field: "time", descending: true }

/** New rows that are not in the list yet. */
export type Waiting = {
  count: number
  /** Whether there are more than were counted. */
  isMore: boolean
}

/** What the table shows about the list. */
export type ListState = {
  status: "loading" | "ready" | "failed"
  error: string | null
  count: number
  /** False while more rows exist than are counted. */
  isCountExact: boolean
  /** Whether a slow search has only part of its first page. */
  isSearching: boolean
  isIndexing: boolean
  /** Exchanges that could not be checked. */
  unreadable: number
  waiting: Waiting | null
  /** Grows whenever a row is different. */
  revision: number
}

const EMPTY: ListState = {
  status: "loading",
  error: null,
  count: 0,
  isCountExact: false,
  isSearching: false,
  isIndexing: false,
  unreadable: 0,
  waiting: null,
  revision: 0,
}

type LoadedPage = { rows: readonly TrafficRow[]; used: number }

const messageOf = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

/** Loads and keeps the rows of one query. */
export class TrafficList {
  readonly #source: TrafficSource
  readonly #query: string
  readonly #sort: TrafficSort | null
  readonly #listeners = new Set<() => void>()
  #stop = new AbortController()
  #unwatch: (() => void) | null = null
  #timer: ReturnType<typeof setTimeout> | undefined

  #state = EMPTY
  #pages = new Map<number, LoadedPage>()
  /** Where each page starts, as far as it is known. */
  #cursors = new Map<number, string | null>([[0, null]])
  #searches = new Map<
    number,
    { done: Promise<void>; stop: AbortController; isKept: boolean }
  >()
  /** New rows in front of the first page. */
  #front: readonly TrafficRow[] = []
  #total: number | null = null
  /** Rows known from pages, when the source does not count them. */
  #known = 0
  #hasMore = false
  #isNewestFirst = false
  /** The newest exchange that the list has taken in. */
  #newest: ExchangeId | null = null
  /** Waiting rows, when all of them are known. */
  #arrived: readonly TrafficRow[] | null = null
  #wanted: [first: number, end: number] = [0, 0]
  #clock = 0
  #isAtTop = true
  #isPaused = false
  #isLooking = false
  #hasNews = false

  constructor(
    source: TrafficSource,
    query: string,
    sort: TrafficSort | null = null
  ) {
    this.#source = source
    this.#query = query
    this.#sort = sort
  }

  /** The current state. It is a new object after every change. */
  readonly getState = (): ListState => this.#state

  /** Hears every change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /** Starts loading and listening. */
  start(): void {
    this.#stop = new AbortController()
    this.#unwatch = this.#source.watch(() => this.#hear())
    void this.reload()
  }

  /** Ends every search and stops listening. */
  dispose(): void {
    this.#stop.abort()
    this.#unwatch?.()
    this.#unwatch = null
    clearTimeout(this.#timer)
    this.#timer = undefined
  }

  /** Returns a row, or undefined while it is not loaded. */
  rowAt(index: number): TrafficRow | undefined {
    const place = index - this.#front.length
    if (place < 0) return this.#front[index]
    return this.#pages.get(Math.floor(place / PAGE_ROWS))?.rows[
      place % PAGE_ROWS
    ]
  }

  /** Finds the place of an exchange among the loaded rows. */
  indexOf(id: ExchangeId): number | null {
    const front = this.#front.findIndex((row) => row.id === id)
    if (front >= 0) return front
    for (const [page, { rows }] of this.#pages) {
      const place = rows.findIndex((row) => row.id === id)
      if (place >= 0) return this.#front.length + page * PAGE_ROWS + place
    }
    return null
  }

  /** Loads the rows that are on screen, and drops searches for rows that no longer are. */
  want(first: number, end: number): void {
    this.#wanted = [first, end]
    const pages = this.#wantedPages()
    for (const [page, search] of this.#searches) {
      if (!search.isKept && !pages.includes(page)) search.stop.abort()
    }
    this.#loadWanted()
  }

  /** Tells the list whether its first row is in view. */
  setAtTop(isAtTop: boolean): void {
    this.#isAtTop = isAtTop
    if (isAtTop) this.#hear()
  }

  /** Stops or continues taking in new rows. */
  setPaused(isPaused: boolean): void {
    this.#isPaused = isPaused
    if (!isPaused) this.#hear()
  }

  /** Takes in the waiting rows. */
  async showNew(): Promise<void> {
    if (this.#isNewestFirst && this.#arrived) {
      this.#prepend(this.#arrived)
    } else await this.reload()
  }

  /** Reads the list again from its start. The old rows stay until the new ones are here. */
  async reload(): Promise<void> {
    const { signal } = this.#stop
    try {
      const first = await this.#search(null, 0, PAGE_ROWS, signal)
      const newest = first.newest_first
        ? first.rows[0]
        : (await this.#search(null, 0, 1, signal, NEWEST)).rows[0]
      for (const search of this.#searches.values()) search.stop.abort()
      this.#searches.clear()
      this.#pages = new Map()
      this.#cursors = new Map([[0, null]])
      this.#front = []
      this.#known = 0
      this.#isNewestFirst = first.newest_first
      this.#newest = newest?.id ?? null
      this.#arrived = null
      this.#keep(0, first)
      this.#publish({ status: "ready", error: null, waiting: null })
      if (first.rows.length < PAGE_ROWS && first.next_cursor !== null) {
        await this.#finishFirstPage(first, signal)
      }
      this.#loadWanted()
    } catch (error) {
      if (signal.aborted) return
      this.#publish({ status: "failed", error: messageOf(error) })
    }
  }

  /**
   * Returns all rows between two places, and loads those that are missing.
   *
   * @param limit Most rows to return.
   */
  async rowsBetween(
    first: number,
    last: number,
    limit: number
  ): Promise<TrafficRow[]> {
    const rows: TrafficRow[] = []
    const end = Math.min(last + 1, first + limit)
    for (let index = first; index < end; index += 1) {
      let row = this.rowAt(index)
      const page = Math.floor((index - this.#front.length) / PAGE_ROWS)
      if (!row && page >= 0) {
        await this.#load(page, true)
        row = this.rowAt(index)
      }
      if (row) rows.push(row)
    }
    return rows
  }

  #search(
    cursor: string | null,
    skip: number,
    limit: number,
    signal: AbortSignal,
    sort = this.#sort
  ): Promise<SearchPage> {
    return this.#source.search(
      { query: this.#query, sort, cursor, skip, limit },
      signal
    )
  }

  /** A slow query returns what it has after a while. Its rows appear while the rest is found. */
  async #finishFirstPage(first: SearchPage, signal: AbortSignal) {
    let page = first
    while (page.rows.length < PAGE_ROWS && page.next_cursor !== null) {
      this.#publish({ isSearching: true })
      page = await this.#continue(page, signal)
      this.#keep(0, page)
    }
    this.#publish({ isSearching: false })
  }

  async #continue(page: SearchPage, signal: AbortSignal): Promise<SearchPage> {
    const missing = PAGE_ROWS - page.rows.length
    const more = await this.#search(page.next_cursor, 0, missing, signal)
    return {
      ...more,
      rows: [...page.rows, ...more.rows],
      unreadable: [...page.unreadable, ...more.unreadable],
    }
  }

  #wantedPages(): number[] {
    const [first, end] = this.#wanted
    const last = Math.min(end, this.#state.count) - 1 - this.#front.length
    const start = Math.max(0, first - this.#front.length)
    const pages: number[] = []
    for (
      let page = Math.floor(start / PAGE_ROWS);
      page * PAGE_ROWS <= last;
      page += 1
    ) {
      pages.push(page)
    }
    return pages
  }

  #loadWanted(): void {
    for (const page of this.#wantedPages()) {
      const loaded = this.#pages.get(page)
      if (loaded) {
        this.#clock += 1
        loaded.used = this.#clock
      } else if (
        !this.#searches.has(page) &&
        this.#searches.size < MAX_SEARCHES
      ) {
        void this.#load(page, false)
      }
    }
  }

  #load(page: number, isKept: boolean): Promise<void> {
    const running = this.#searches.get(page)
    if (running) {
      running.isKept ||= isKept
      return running.done
    }
    const stop = new AbortController()
    const signal = AbortSignal.any([stop.signal, this.#stop.signal])
    const done = this.#read(page, signal)
      .then((found) => {
        if (signal.aborted) return
        this.#keep(page, found)
        this.#publish({ error: null })
      })
      .catch((error: unknown) => {
        if (!signal.aborted) this.#publish({ error: messageOf(error) })
      })
      .finally(() => {
        if (this.#searches.get(page)?.stop !== stop) return
        this.#searches.delete(page)
        if (!this.#stop.signal.aborted && this.#state.error === null) {
          this.#loadWanted()
        }
      })
    this.#searches.set(page, { done, stop, isKept })
    return done
  }

  async #read(page: number, signal: AbortSignal): Promise<SearchPage> {
    let start = page
    while (start > 0 && !this.#cursors.has(start)) start -= 1
    const cursor = this.#cursors.get(start) ?? null
    const skip = (page - start) * PAGE_ROWS
    let found = await this.#search(cursor, skip, PAGE_ROWS, signal)
    while (found.rows.length < PAGE_ROWS && found.next_cursor !== null) {
      found = await this.#continue(found, signal)
    }
    return found
  }

  #keep(page: number, found: SearchPage): void {
    this.#clock += 1
    this.#pages.set(page, { rows: found.rows, used: this.#clock })
    if (found.next_cursor !== null) {
      this.#cursors.set(page + 1, found.next_cursor)
    }
    const end = page * PAGE_ROWS + found.rows.length
    if (end >= this.#known) {
      this.#known = end
      this.#hasMore = found.next_cursor !== null
    }
    if (page === 0) this.#total = found.total
    this.#state = {
      ...this.#state,
      isIndexing: found.indexing,
      unreadable: Math.max(this.#state.unreadable, found.unreadable.length),
    }
    this.#forgetPages()
  }

  #forgetPages(): void {
    if (this.#pages.size <= MAX_PAGES) return
    const wanted = this.#wantedPages()
    const oldest = [...this.#pages]
      // The first page has no cursor, so reading it again later would give newer rows.
      .filter(([page]) => page !== 0 && !wanted.includes(page))
      .sort(([, left], [, right]) => left.used - right.used)
      .slice(0, this.#pages.size - MAX_PAGES)
    for (const [page] of oldest) this.#pages.delete(page)
  }

  #hear(): void {
    this.#hasNews = true
    if (this.#timer !== undefined || this.#stop.signal.aborted) return
    this.#timer = setTimeout(() => {
      this.#timer = undefined
      void this.#look()
    }, LIVE_INTERVAL)
  }

  /** Counts what is newer than the list, and reads the visible rows again. */
  async #look(): Promise<void> {
    if (this.#isLooking || !this.#hasNews || this.#state.status !== "ready") {
      return
    }
    this.#isLooking = true
    this.#hasNews = false
    const { signal } = this.#stop
    try {
      const page = await this.#search(
        null,
        0,
        PAGE_ROWS,
        signal,
        this.#isNewestFirst ? this.#sort : NEWEST
      )
      await this.#takeIn(page)
      await this.#refresh(page.rows, signal)
    } catch (error) {
      if (!signal.aborted) this.#publish({ error: messageOf(error) })
    } finally {
      this.#isLooking = false
      // More may have arrived while this look was running.
      if (this.#wasHeardAgain()) this.#hear()
    }
  }

  #wasHeardAgain(): boolean {
    return this.#hasNews && !this.#stop.signal.aborted
  }

  async #takeIn(page: SearchPage): Promise<void> {
    const newest = this.#newest
    if (newest === null) {
      if (page.rows.length > 0) await this.reload()
      return
    }
    const place = page.rows.findIndex((row) => row.id === newest)
    if (place === 0) return
    const isAllKnown = place > 0
    const fresh = isAllKnown ? page.rows.slice(0, place) : page.rows
    const isFollowing = this.#isNewestFirst && this.#isAtTop && !this.#isPaused
    if (isFollowing) {
      const isTooLong = this.#front.length + place > MAX_FRONT_ROWS
      if (isAllKnown && !isTooLong) this.#prepend(fresh)
      else await this.reload()
      return
    }
    this.#arrived = isAllKnown ? fresh : null
    const counted =
      this.#total === null || page.total === null
        ? null
        : page.total - this.#total - this.#front.length
    const isCounted = isAllKnown || (counted !== null && counted > 0)
    this.#publish({
      waiting: {
        count: isAllKnown ? place : Math.max(counted ?? 0, fresh.length),
        isMore: !isCounted && page.next_cursor !== null,
      },
    })
  }

  #prepend(rows: readonly TrafficRow[]): void {
    this.#front = [...rows, ...this.#front]
    this.#newest = rows[0]?.id ?? this.#newest
    this.#arrived = null
    this.#publish({ waiting: null })
  }

  /** Marks can change on any row. Rows only change in place, so nothing on screen moves. */
  async #refresh(newest: readonly TrafficRow[], signal: AbortSignal) {
    this.#replace(newest)
    for (const page of this.#wantedPages()) {
      const loaded = this.#pages.get(page)
      if (loaded) this.#replace((await this.#read(page, signal)).rows)
    }
  }

  #replace(rows: readonly TrafficRow[]): void {
    const fresh = new Map(rows.map((row) => [row.id, row]))
    const changed: ExchangeId[] = []
    const update = (old: TrafficRow) => {
      const row = fresh.get(old.id)
      if (!row || row.changed === old.changed) return old
      changed.push(row.id)
      return row
    }
    const front = this.#front.map(update)
    const pages = [...this.#pages].map(
      ([number, page]) =>
        [number, { ...page, rows: page.rows.map(update) }] as const
    )
    if (changed.length === 0) return
    this.#front = front
    this.#pages = new Map(pages)
    this.#publish({})
  }

  #publish(change: Partial<ListState>): void {
    const inPages = this.#total ?? this.#known + (this.#hasMore ? PAGE_ROWS : 0)
    this.#state = {
      ...this.#state,
      ...change,
      count: this.#front.length + inPages,
      isCountExact: this.#total !== null || !this.#hasMore,
      revision: this.#state.revision + 1,
    }
    for (const listener of this.#listeners) listener()
  }
}
