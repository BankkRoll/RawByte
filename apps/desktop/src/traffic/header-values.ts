/** Loads the values of custom columns for the rows on screen. */
import {
  type ExchangeId,
  type HeaderColumn,
  MAX_PAGE_ROWS,
  type TrafficSource,
} from "./source.ts"

const MOST_ROWS = 5_000
/** Rows pass quickly while scrolling, so only those that stay are asked for. */
const DELAY = 80

/** Keeps header values of recent rows. A row never changes its headers, so they stay valid. */
export class HeaderValues {
  readonly #source: TrafficSource
  readonly #columns: readonly HeaderColumn[]
  readonly #listeners = new Set<() => void>()
  readonly #values = new Map<ExchangeId, readonly (string | null)[]>()
  #timer: ReturnType<typeof setTimeout> | undefined
  #stop: AbortController | null = null
  #version = 0

  constructor(source: TrafficSource, columns: readonly HeaderColumn[]) {
    this.#source = source
    this.#columns = columns
  }

  /** Hears when values arrive. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
      if (this.#listeners.size > 0) return
      clearTimeout(this.#timer)
      this.#stop?.abort()
    }
  }

  /** Changes when values arrive. */
  readonly getVersion = (): number => this.#version

  /** Returns a value, or null while it is unknown. */
  valueOf(id: ExchangeId, column: number): string | null {
    return this.#values.get(id)?.[column] ?? null
  }

  /** Asks for the values of the rows on screen. */
  want(ids: readonly ExchangeId[]): void {
    if (this.#columns.length === 0) return
    const missing = ids
      .filter((id) => !this.#values.has(id))
      .slice(0, MAX_PAGE_ROWS)
    clearTimeout(this.#timer)
    if (missing.length === 0) return
    this.#timer = setTimeout(() => void this.#load(missing), DELAY)
  }

  async #load(ids: readonly ExchangeId[]): Promise<void> {
    this.#stop?.abort()
    const stop = new AbortController()
    this.#stop = stop
    // A failure leaves the cells empty, and the next scroll asks again.
    const lists = await this.#source
      .headers(ids, this.#columns, stop.signal)
      .catch(() => null)
    if (lists === null || stop.signal.aborted) return
    if (this.#values.size > MOST_ROWS) this.#values.clear()
    ids.forEach((id, index) => this.#values.set(id, lists[index] ?? []))
    this.#version += 1
    for (const listener of this.#listeners) listener()
  }
}
