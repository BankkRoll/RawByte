/**
 * The open requests and groups.
 *
 * Responsibilities: keep the list as the engine has it, hold the work on every request that was
 * opened, and send groups.
 */
import type { OpenApproval } from "@/approval/source"
import type { MarkColor } from "@/traffic/marks"
import type { ExchangeId } from "@/traffic/source"

import type {
  Group,
  GroupCheck,
  GroupId,
  GroupOrder,
  GroupResult,
  ReplaySource,
  Run,
  Sent,
  Tab,
  TabChange,
  TabId,
  TabOrigin,
  Workspace,
} from "./source"
import { SendRefused } from "./source"
import { type Refusal, TabWork } from "./tab-work"

/** What is open: one request, or a group to send. */
export type Active =
  { kind: "tab"; id: TabId } | { kind: "group"; id: GroupId } | null

/** A group on its way to be sent. */
export type GroupState = {
  id: GroupId
  /** The requests to send, in order. */
  tabs: readonly TabId[]
  order: GroupOrder
  check: GroupCheck | null
  checkError: string | null
  run: {
    approval: OpenApproval | null
    sent: Sent | null
    isCancelling: boolean
  } | null
  results: ReadonlyMap<TabId, GroupResult>
  refusal: Refusal | null
}

/** The list and what is open. */
export type ReplayState = {
  status: "loading" | "ready" | "failed"
  error: string | null
  groups: readonly Group[]
  tabs: readonly Tab[]
  active: Active
  /** Every group that was opened to be sent. A run goes on while something else is open. */
  plans: ReadonlyMap<GroupId, GroupState>
}

const messageOf = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

/** Lists the requests of a group in their order. */
export const tabsOf = (tabs: readonly Tab[], group: GroupId | null): Tab[] =>
  tabs.filter((tab) => tab.group === group)

/** Holds the requests of one project. It outlives the tab of the screen. */
export class ReplayStore {
  readonly source: ReplaySource
  readonly #listeners = new Set<() => void>()
  readonly #works = new Map<TabId, TabWork>()
  #closing = new AbortController()
  #stopWatching: (() => void) | null = null
  #state: ReplayState = {
    status: "loading",
    error: null,
    groups: [],
    tabs: [],
    active: null,
    plans: new Map(),
  }
  /** Counts changes that this window made to the list. */
  #changes = 0
  readonly #checking = new Map<GroupId, AbortController>()
  readonly #runs = new Map<GroupId, Run<unknown>>()

  constructor(source: ReplaySource) {
    this.source = source
  }

  /** Reads the list and follows its changes until `dispose`. It can start again after that. */
  start(): void {
    this.#closing = new AbortController()
    this.#stopWatching = this.source.watch(
      (tab) => {
        if (tab === null) void this.load()
        else void this.#works.get(tab)?.readVersions()
      },
      () => {
        for (const work of this.#works.values()) work.recheck()
      }
    )
    void this.load()
  }

  /** Reads the current state. It is the same object until something changes. */
  readonly get = (): ReplayState => this.#state

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }

  /** Reads the list. */
  async load(): Promise<void> {
    const { signal } = this.#closing
    if (this.#state.status === "failed") this.#set({ status: "loading" })
    try {
      let changes: number
      let found: Workspace
      do {
        changes = this.#changes
        found = await this.source.load(signal)
        // What was read before a change of this window would take that change back.
      } while (changes !== this.#changes && !signal.aborted)
      const { active, ...list } = found
      const isFirst = this.#state.status !== "ready"
      this.#set({ status: "ready", error: null })
      this.#take(list)
      const first = list.tabs.find(({ id }) => id === active) ?? list.tabs[0]
      if (isFirst && first && this.#state.active === null) this.open(first.id)
    } catch (error) {
      if (signal.aborted) return
      this.#set({ status: "failed", error: messageOf(error) })
    }
  }

  #take({ groups, tabs }: Pick<Workspace, "groups" | "tabs">): void {
    const { active } = this.#state
    const isOpen =
      active === null ||
      (active.kind === "tab"
        ? tabs.some(({ id }) => id === active.id)
        : groups.some(({ id }) => id === active.id))
    this.#changes += 1
    this.#set({ groups, tabs, ...(!isOpen && { active: null }) })
  }

  /** The work on a request. It is made when somebody asks for it first. */
  work(id: TabId): TabWork {
    const known = this.#works.get(id)
    if (known) return known
    const work = new TabWork(this.source, id, (tab) => this.#replaceTab(tab))
    this.#works.set(id, work)
    return work
  }

  #replaceTab(tab: Tab): void {
    this.#changes += 1
    this.#set({
      tabs: this.#state.tabs.map((old) => (old.id === tab.id ? tab : old)),
    })
  }

  /** Opens a request. */
  open(id: TabId): void {
    this.#set({ active: { kind: "tab", id } })
    // Only the next start uses it, so a failure is no reason to disturb anyone.
    this.source.setActive(id).catch(() => undefined)
  }

  /** Makes a request and opens it. */
  async create(origin: TabOrigin, group: GroupId | null = null): Promise<Tab> {
    if (origin.kind === "tab") await this.#works.get(origin.id)?.flush()
    const tab = await this.source.createTab(origin, group)
    this.#changes += 1
    const others = this.#state.tabs.filter(({ id }) => id !== tab.id)
    this.#set({ tabs: [...others, tab] })
    this.open(tab.id)
    return tab
  }

  /** Makes a request from each exchange and opens the last one. */
  async createFrom(ids: readonly ExchangeId[]): Promise<void> {
    for (const id of ids) await this.create({ kind: "exchange", id })
  }

  async changeTab(id: TabId, change: TabChange): Promise<void> {
    this.#replaceTab(await this.source.changeTab(id, change))
  }

  async moveTab(
    id: TabId,
    group: GroupId | null,
    before: TabId | null
  ): Promise<void> {
    this.#take(await this.source.moveTab(id, group, before))
  }

  /** Takes a request out of the list and opens its neighbor. */
  async close(id: TabId): Promise<void> {
    const { tabs, active } = this.#state
    await this.#works.get(id)?.flush()
    await this.source.closeTab(id)
    this.#works.get(id)?.dispose()
    this.#works.delete(id)
    const place = tabs.findIndex((tab) => tab.id === id)
    const rest = tabs.filter((tab) => tab.id !== id)
    this.#changes += 1
    this.#set({ tabs: rest })
    if (active?.kind !== "tab" || active.id !== id) return
    const next = rest[Math.min(place, rest.length - 1)]
    if (next) this.open(next.id)
    else this.#set({ active: null })
  }

  async reopen(id: TabId): Promise<void> {
    this.#take(await this.source.reopenTab(id))
    this.open(id)
  }

  async createGroup(name: string, color: MarkColor | null): Promise<Group> {
    const group = await this.source.createGroup(name, color)
    this.#changes += 1
    const others = this.#state.groups.filter(({ id }) => id !== group.id)
    this.#set({ groups: [...others, group] })
    return group
  }

  async changeGroup(
    id: GroupId,
    change: { name?: string; color?: MarkColor | null }
  ): Promise<void> {
    const group = await this.source.changeGroup(id, change)
    this.#changes += 1
    this.#set({
      groups: this.#state.groups.map((old) => (old.id === id ? group : old)),
    })
  }

  async removeGroup(id: GroupId): Promise<void> {
    this.#take(await this.source.removeGroup(id))
  }

  /** Opens a group to send it. Nothing is sent yet. */
  openGroup(id: GroupId): void {
    const [order = "sequence"] = this.source.limits.orders
    const old = this.#state.plans.get(id)
    if (!old?.run) {
      this.#setPlan(id, {
        id,
        tabs: tabsOf(this.#state.tabs, id).map((tab) => tab.id),
        order: old?.order ?? order,
        check: null,
        checkError: null,
        run: null,
        results: new Map(),
        refusal: null,
      })
      void this.checkGroup(id)
    }
    this.#set({ active: { kind: "group", id } })
  }

  /** Changes what is sent or in which order. */
  planGroup(
    id: GroupId,
    change: Partial<Pick<GroupState, "tabs" | "order">>
  ): void {
    this.#changePlan(id, { ...change, results: new Map(), refusal: null })
    void this.checkGroup(id)
  }

  /** Asks how many requests the group sends, and what the gate says. */
  async checkGroup(id: GroupId): Promise<void> {
    const plan = this.#state.plans.get(id)
    if (!plan) return
    this.#checking.get(id)?.abort()
    const checking = new AbortController()
    this.#checking.set(id, checking)
    this.#changePlan(id, { check: null, checkError: null })
    try {
      // The engine sends what is stored, so what is on screen has to be stored first.
      await Promise.all(
        plan.tabs.map(async (tab) => this.#works.get(tab)?.flush())
      )
      const check = await this.source.checkGroup(
        { tabs: plan.tabs, order: plan.order },
        checking.signal
      )
      if (!checking.signal.aborted) this.#changePlan(id, { check })
    } catch (error) {
      if (checking.signal.aborted) return
      this.#changePlan(id, { checkError: messageOf(error) })
    }
  }

  /** Sends the group as it is planned. */
  async sendGroup(id: GroupId): Promise<void> {
    const plan = this.#state.plans.get(id)
    if (!plan || plan.run) return
    const { tabs, order } = plan
    const running = this.source.sendGroup({ tabs, order }, (event) => {
      const now = this.#state.plans.get(id)
      if (!now?.run) return
      if (event.kind === "asks") {
        this.#changePlan(id, { run: { ...now.run, approval: event.approval } })
        return
      }
      if (event.kind === "sending") {
        const { sent } = event
        this.#changePlan(id, { run: { ...now.run, approval: null, sent } })
        return
      }
      const { result } = event
      this.#changePlan(id, {
        run: { ...now.run, approval: null },
        results: new Map(now.results).set(result.tab, result),
      })
      if (result.version) {
        this.#works.get(result.tab)?.addVersion(result.version)
      }
    })
    this.#runs.set(id, running)
    this.#changePlan(id, {
      run: { approval: null, sent: null, isCancelling: false },
      results: new Map(),
      refusal: null,
    })
    try {
      const results = await running.done
      this.#changePlan(id, {
        run: null,
        results: new Map(results.map((result) => [result.tab, result])),
      })
    } catch (error) {
      this.#changePlan(id, {
        run: null,
        refusal: {
          kind: error instanceof SendRefused ? error.kind : "failed",
          reason: messageOf(error),
        },
      })
    }
    this.#runs.delete(id)
  }

  /** Stops the group. Requests that had not begun are not sent. */
  cancelGroup(id: GroupId): void {
    const plan = this.#state.plans.get(id)
    const running = this.#runs.get(id)
    if (!plan?.run || !running) return
    this.#changePlan(id, { run: { ...plan.run, isCancelling: true } })
    running.cancel()
  }

  #changePlan(id: GroupId, change: Partial<GroupState>): void {
    const plan = this.#state.plans.get(id)
    if (plan) this.#setPlan(id, { ...plan, ...change })
  }

  #setPlan(id: GroupId, plan: GroupState): void {
    this.#set({ plans: new Map(this.#state.plans).set(id, plan) })
  }

  /** Stores every open draft now, as before the window closes. */
  flush(): void {
    for (const work of this.#works.values()) void work.flush()
  }

  /** Stops listening and stores what is open. Requests on their way are not stopped. */
  dispose(): void {
    this.#stopWatching?.()
    this.#stopWatching = null
    this.#closing.abort()
    for (const checking of this.#checking.values()) checking.abort()
    for (const work of this.#works.values()) work.dispose()
    this.#works.clear()
  }

  #set(change: Partial<ReplayState>): void {
    this.#state = { ...this.#state, ...change }
    for (const listener of this.#listeners) listener()
  }
}
