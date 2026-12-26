/**
 * The proxy and what waits in it, as the window knows them.
 *
 * Responsibilities: read again whenever something may have changed, keep the edits of waiting items,
 * and make sure that a decision reaches exactly the item that the person saw.
 */
import type {
  CaptureSettings,
  CaptureSource,
  Decided,
  ItemOutput,
  LeftOver,
  ProxyOutput,
  RunId,
  SwitchSettings,
} from "./source"

/** Most steps that undo brings back in one item. */
const MOST_UNDO_STEPS = 100

/** Nothing waits. */
export const NOTHING_HELD: SwitchSettings = {
  requests: false,
  responses: false,
  messages: false,
  outside: false,
}

/** The bytes that a person writes for one waiting item. */
export type Draft = {
  /** Whether they replace what waits, or answer the browser in place of the server. */
  purpose: "edit" | "answer"
  /** What waits, unchanged. */
  original: Uint8Array
  bytes: Uint8Array
  isHttp2: boolean
  past: readonly Uint8Array[]
  future: readonly Uint8Array[]
  /** Counts changes that did not come from typing. */
  revision: number
}

/** What the window knows. */
export type CaptureView = {
  phase: "loading" | "ready" | "failed"
  /** Why the last reading failed. */
  error: string | null
  proxy: ProxyOutput | null
  settings: CaptureSettings | null
  isStopped: boolean
  /** What waits, oldest first. */
  items: readonly ItemOutput[]
  /** How many wait in total. */
  waiting: number
  /** The item that the person looks at. */
  active: number | null
  /** Whether the item that the person looked at went away by itself. */
  hasLost: boolean
  drafts: ReadonlyMap<number, Draft>
  work: "starting" | "stopping" | null
  /** Switches that wait for the person to say what happens to the items they let go. */
  asksAbout: SwitchSettings | null
}

const START: CaptureView = {
  phase: "loading",
  error: null,
  proxy: null,
  settings: null,
  isStopped: false,
  items: [],
  waiting: 0,
  active: null,
  hasLost: false,
  drafts: new Map(),
  work: null,
  asksAbout: null,
}

/** Whether any traffic waits for decisions. */
export const isHolding = ({ requests, responses, messages }: SwitchSettings) =>
  requests || responses || messages

/** Whether an item goes on when these switches apply. */
export function isLetGo({ kind }: ItemOutput, next: SwitchSettings): boolean {
  switch (kind) {
    case "request":
      return !next.requests
    case "response":
      return !next.responses
    case "outside":
      return !(next.requests && next.outside)
    case "message_to_server":
    case "message_to_browser":
      return !next.messages
  }
}

/** Whether a draft differs from what waits. */
export const isChanged = ({ purpose, bytes, original }: Draft): boolean =>
  purpose === "answer" ||
  bytes.length !== original.length ||
  bytes.some((byte, index) => byte !== original[index])

/** Follows one source until it is disposed. */
export class CaptureStore {
  readonly source: CaptureSource
  readonly #listeners = new Set<() => void>()
  /** Items that were decided here. An older list may still name them. */
  readonly #decided = new Set<number>()
  #view = START
  #run: RunId | null = null
  #reading: Promise<void> | null = null
  #isStale = false
  #isOver = false
  #stopWatching: (() => void) | undefined
  /** The switches from before the last time everything went on without waiting. */
  #lastHeld: SwitchSettings = { ...NOTHING_HELD, requests: true }

  constructor(source: CaptureSource) {
    this.source = source
  }

  /** Reads the current view. */
  readonly get = (): CaptureView => this.#view

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /** Starts to follow the source. */
  start(): void {
    this.#isOver = false
    this.#stopWatching = this.source.watch(() => void this.refresh())
    void this.refresh()
  }

  /** Stops. Nothing changes any more after it. */
  dispose(): void {
    this.#isOver = true
    this.#stopWatching?.()
  }

  /**
   * Reads everything again. Calls during a reading lead to one more reading after it, so the last
   * change is never missed and many changes do not pile up.
   */
  refresh(): Promise<void> {
    this.#isStale = true
    this.#reading ??= this.#readAll().finally(() => {
      this.#reading = null
    })
    return this.#reading
  }

  /** Starts the proxy. @returns What the person should know. */
  startProxy(port: number | null): Promise<string[]> {
    return this.#work("starting", () => this.source.start(port))
  }

  /** Stops the proxy. What waits is dropped. */
  stopProxy(): Promise<void> {
    return this.#work("stopping", () => this.source.stop())
  }

  /** Changes which hosts are captured. */
  set(
    settings: Pick<CaptureSettings, "pass_through" | "records_outside">
  ): Promise<void> {
    return this.#andRefresh(() => this.source.set(settings))
  }

  /** Runs work of the source and reads everything afterwards, whatever came of it. */
  async #andRefresh<Value>(work: () => Promise<Value>): Promise<Value> {
    try {
      return await work()
    } finally {
      await this.refresh()
    }
  }

  async #work<Value>(
    name: NonNullable<CaptureView["work"]>,
    work: () => Promise<Value>
  ): Promise<Value> {
    this.#set({ work: name })
    try {
      return await this.#andRefresh(work)
    } finally {
      this.#set({ work: null })
    }
  }

  // ---------------------------------------------------------------------------
  // Switches
  // ---------------------------------------------------------------------------

  /** Holds what was held the last time, or lets everything go on. */
  async toggle(): Promise<void> {
    const { proxy } = this.#view
    if (!proxy) return
    if (isHolding(proxy.switches)) await this.hold(NOTHING_HELD)
    else await this.hold(this.#lastHeld)
  }

  /**
   * Chooses what waits. When that would let go of something that waits, nothing changes until the
   * person has said what happens to it.
   *
   * @param whenOff What the person said.
   */
  async hold(next: SwitchSettings, whenOff: LeftOver | null = null) {
    const isAsked = () => this.#view.items.some((item) => isLetGo(item, next))
    if (whenOff === null && isAsked()) {
      this.#set({ asksAbout: next })
      return
    }
    const before = this.#view.proxy?.switches
    try {
      await this.#andRefresh(() => this.source.hold(next, whenOff))
    } catch (error) {
      // Something can have arrived since the last reading.
      if (whenOff !== null || !isAsked()) throw error
      this.#set({ asksAbout: next })
      return
    }
    if (before && isHolding(before) && !isHolding(next)) this.#lastHeld = before
    this.#set({ asksAbout: null })
  }

  /** Leaves the switches as they are. */
  keepHolding(): void {
    this.#set({ asksAbout: null })
  }

  /** Replaces the hosts whose traffic never waits. */
  async skipHosts(hosts: readonly string[]): Promise<void> {
    const { proxy } = this.#view
    if (!proxy) return
    await this.#andRefresh(() => this.source.hold(proxy.switches, null, hosts))
  }

  // ---------------------------------------------------------------------------
  // Waiting items
  // ---------------------------------------------------------------------------

  /** Looks at an item. */
  choose(item: number): void {
    this.#set({ active: item, hasLost: false })
  }

  /** Takes the bytes that were read for an item. An edit that has begun stays. */
  open(item: number, original: Uint8Array, isHttp2: boolean): void {
    if (this.#view.drafts.has(item)) return
    this.#setDraft(item, {
      purpose: "edit",
      original,
      bytes: original,
      isHttp2,
      past: [],
      future: [],
      revision: 0,
    })
  }

  /** Writes other bytes for an item. */
  write(item: number, bytes: Uint8Array, isTyped: boolean): void {
    const draft = this.#view.drafts.get(item)
    if (!draft) return
    this.#setDraft(item, {
      ...draft,
      bytes,
      past: [...draft.past, draft.bytes].slice(-MOST_UNDO_STEPS),
      future: [],
      revision: draft.revision + (isTyped ? 0 : 1),
    })
  }

  /** Takes back the last change of an item, or brings it back. */
  step(item: number, way: "undo" | "redo"): void {
    const draft = this.#view.drafts.get(item)
    if (!draft) return
    const { bytes, past, future, revision } = draft
    const next = way === "undo" ? past.at(-1) : future.at(-1)
    if (!next) return
    this.#setDraft(item, {
      ...draft,
      bytes: next,
      past: way === "undo" ? past.slice(0, -1) : [...past, bytes],
      future: way === "undo" ? [...future, bytes] : future.slice(0, -1),
      revision: revision + 1,
    })
  }

  /** Begins an answer, or goes back to what waits. */
  setPurpose(item: number, purpose: Draft["purpose"], bytes: Uint8Array): void {
    const draft = this.#view.drafts.get(item)
    if (!draft) return
    const revision = draft.revision + 1
    this.#setDraft(item, {
      ...draft,
      purpose,
      bytes,
      past: [],
      future: [],
      revision,
    })
  }

  /** Lets an item go on, with the changes of the person. */
  forward(item: number): Promise<Decided | null> {
    const draft = this.#view.drafts.get(item)
    return this.#decide([item], (run) =>
      draft && isChanged(draft)
        ? this.source[draft.purpose](run, item, draft.bytes)
        : this.source.forward(run, [item])
    )
  }

  /** Drops an item. */
  drop(item: number): Promise<Decided | null> {
    return this.#decide([item], (run) => this.source.drop(run, [item]))
  }

  /**
   * Lets everything in the list go on. Changed items go on with their changes, and one with an
   * unfinished answer stays.
   */
  async forwardAll(): Promise<undefined> {
    const { items, drafts } = this.#view
    const changed: number[] = []
    const others: number[] = []
    for (const { item } of items) {
      const draft = drafts.get(item)
      if (draft?.purpose === "answer") continue
      if (draft && isChanged(draft)) changed.push(item)
      else others.push(item)
    }
    const works: Promise<unknown>[] = changed.map((item) => this.forward(item))
    if (others.length > 0) {
      works.push(
        this.#decide(others, (run) => this.source.forward(run, others))
      )
    }
    const failed = (await Promise.allSettled(works)).find(
      (result) => result.status === "rejected"
    )
    if (failed) throw failed.reason
  }

  /** Lets a request go on and holds responses from now on, so that its response can be edited. */
  async editResponse(item: number): Promise<Decided | null> {
    const { proxy } = this.#view
    if (!proxy) return null
    if (!proxy.switches.responses) {
      await this.source.hold({ ...proxy.switches, responses: true }, null)
    }
    return this.forward(item)
  }

  /**
   * Decides items once. They leave the list at once, and come back when the decision fails.
   *
   * @returns Null when every one of them was already decided.
   */
  async #decide(
    items: readonly number[],
    work: (run: RunId) => Promise<Decided>
  ): Promise<Decided | null> {
    const run = this.#run
    if (run === null || items.some((item) => this.#decided.has(item))) {
      return null
    }
    for (const item of items) this.#decided.add(item)
    const { drafts } = this.#view
    this.#show(this.#view.items, this.#view.waiting)
    try {
      const done = await work(run)
      void this.refresh()
      return done
    } catch (error) {
      if (this.#run === run) {
        for (const item of items) this.#decided.delete(item)
        const lost = items.flatMap((item) => {
          const draft = drafts.get(item)
          return draft ? [[item, draft] as const] : []
        })
        this.#set({ drafts: new Map([...this.#view.drafts, ...lost]) })
      }
      await this.refresh()
      const [first] = items
      if (first !== undefined && this.#has(first)) this.choose(first)
      throw error
    }
  }

  // ---------------------------------------------------------------------------
  // Reading
  // ---------------------------------------------------------------------------

  async #readAll(): Promise<void> {
    while (this.#isStale && !this.#isOver) {
      this.#isStale = false
      try {
        const state = await this.source.state()
        const list = state.proxy ? await this.source.items() : null
        if (this.#hasEnded()) return
        const run = list?.run ?? null
        if (run !== this.#run) {
          this.#run = run
          this.#decided.clear()
          this.#view = {
            ...this.#view,
            items: [],
            active: null,
            hasLost: false,
            drafts: new Map(),
            asksAbout: null,
          }
        }
        this.#view = { ...this.#view, ...state, phase: "ready", error: null }
        this.#show(list?.items ?? [], list?.total ?? 0)
      } catch (error) {
        const reason = error instanceof Error ? error.message : String(error)
        this.#set({ phase: "failed", error: reason })
      }
    }
  }

  /** Asks again after waiting, when the compiler still believes the earlier answer. */
  #hasEnded(): boolean {
    return this.#isOver
  }

  #has(item: number): boolean {
    return this.#view.items.some((known) => known.item === item)
  }

  /** Shows a list without what was decided here, and chooses what the person looks at. */
  #show(all: readonly ItemOutput[], total: number): void {
    const old = this.#view
    const items = all.filter(({ item }) => !this.#decided.has(item))
    const isThere = (item: number) => items.some((known) => known.item === item)
    let { active, hasLost } = old
    if (active !== null && !isThere(active)) {
      if (this.#decided.has(active)) {
        const place = old.items.findIndex(({ item }) => item === active)
        const next =
          old.items.slice(place + 1).find(({ item }) => isThere(item)) ??
          items.at(-1)
        active = next?.item ?? null
      } else {
        // Another item in its place could get the decision that was meant for this one.
        active = null
        hasLost = true
      }
    }
    if (active === null && !hasLost) active = items[0]?.item ?? null
    if (items.length === 0) hasLost = false
    const { asksAbout } = old
    this.#set({
      items,
      waiting: Math.max(items.length, total - (all.length - items.length)),
      active,
      hasLost,
      drafts: new Map([...old.drafts].filter(([item]) => isThere(item))),
      asksAbout:
        asksAbout && items.some((item) => isLetGo(item, asksAbout))
          ? asksAbout
          : null,
    })
  }

  #setDraft(item: number, draft: Draft): void {
    if (!this.#has(item)) return
    this.#set({ drafts: new Map(this.#view.drafts).set(item, draft) })
  }

  #set(change: Partial<CaptureView>): void {
    if (this.#isOver) return
    this.#view = { ...this.#view, ...change }
    for (const listener of this.#listeners) listener()
  }
}
