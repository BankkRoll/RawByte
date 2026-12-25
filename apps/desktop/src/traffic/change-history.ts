import type { TrafficAnnotateInput } from "@rawbyte/protocol"
import { toast } from "sonner"

import { t } from "@/messages"

import {
  type ExchangeId,
  MAX_MARKED_ROWS,
  type RecordedActionId,
  type TrafficSource,
} from "./source"

/** One change that can be undone. It can consist of several recorded actions. */
type Change = readonly RecordedActionId[]

/** The changes of the screen, oldest first. */
export type Changes = { done: readonly Change[]; undone: readonly Change[] }

const MOST_CHANGES = 100

const messageOf = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

/** What a change to many exchanges did before it ended. */
export type Outcome = {
  actions: RecordedActionId[]
  done: number
  /** Why it stopped early, or null when it finished. */
  problem: string | null
}

/** Splits exchanges into groups that the source accepts. */
function* groupsOf(ids: readonly ExchangeId[], size: number) {
  for (let at = 0; at < ids.length; at += size) yield ids.slice(at, at + size)
}

/** Changes the marks of any number of exchanges. It stops at the first failure and says how far it came. */
export async function annotateAll(
  source: TrafficSource,
  ids: readonly ExchangeId[],
  change: Omit<TrafficAnnotateInput, "exchanges">
): Promise<Outcome> {
  const actions: RecordedActionId[] = []
  let done = 0
  try {
    for (const exchanges of groupsOf(ids, MAX_MARKED_ROWS)) {
      const { action } = await source.annotate({ ...change, exchanges })
      actions.push(action)
      done += exchanges.length
    }
    return { actions, done, problem: null }
  } catch (error) {
    return { actions, done, problem: messageOf(error) }
  }
}

/** Saves exchanges as evidence, one after the other. */
export async function pinAll(
  source: TrafficSource,
  ids: readonly ExchangeId[],
  note: string
): Promise<Outcome> {
  const actions: RecordedActionId[] = []
  try {
    for (const exchange of ids) {
      actions.push((await source.pin({ exchange, note })).action)
    }
    return { actions, done: actions.length, problem: null }
  } catch (error) {
    return { actions, done: actions.length, problem: messageOf(error) }
  }
}

/** Keeps the changes that were made on this screen, so that each one can be undone as a whole. */
export class ChangeHistory {
  readonly #source: Pick<TrafficSource, "undo" | "redo">
  readonly #listeners = new Set<() => void>()
  #state: Changes = { done: [], undone: [] }

  constructor(source: Pick<TrafficSource, "undo" | "redo">) {
    this.#source = source
  }

  /** The current changes. It is a new object after every change. */
  readonly getState = (): Changes => this.#state

  /** Hears every change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /** Reports what a change did, and keeps it for undo. */
  report({ actions, done, problem }: Outcome, count: number): void {
    if (actions.length > 0) {
      this.#put({
        done: [...this.#state.done, actions].slice(-MOST_CHANGES),
        undone: [],
      })
    }
    const action =
      actions.length === 0
        ? undefined
        : { label: t("traffic.undo"), onClick: () => void this.undo() }
    if (problem !== null) {
      toast.error(t("traffic.actionFailed"), {
        description: t("traffic.markedPart", { done, count, reason: problem }),
        action,
      })
      return
    }
    toast.success(
      count === 1 ? t("traffic.markedOne") : t("traffic.marked", { count }),
      { id: "traffic-change", action }
    )
  }

  /** Undoes the last change, from its end to its start. */
  async undo(): Promise<void> {
    const { done, undone } = this.#state
    const change = done.at(-1)
    if (!change) return
    // The change moves first, so that two quick undos never take the same one.
    this.#put({ done: done.slice(0, -1), undone: [...undone, change] })
    try {
      for (const action of change.toReversed()) await this.#source.undo(action)
      toast.success(t("traffic.undone"), {
        id: "traffic-change",
        action: undefined,
      })
    } catch (error) {
      fail(error)
    }
  }

  /** Does the last undone change again. */
  async redo(): Promise<void> {
    const { done, undone } = this.#state
    const change = undone.at(-1)
    if (!change) return
    this.#put({ done: [...done, change], undone: undone.slice(0, -1) })
    try {
      for (const action of change) await this.#source.redo(action)
      toast.success(t("traffic.redone"), {
        id: "traffic-change",
        action: undefined,
      })
    } catch (error) {
      fail(error)
    }
  }

  #put(next: Changes): void {
    this.#state = next
    for (const listener of this.#listeners) listener()
  }
}

const fail = (error: unknown) =>
  toast.error(t("traffic.actionFailed"), { description: messageOf(error) })
