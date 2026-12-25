/** Where the buttons are, and whether a person can see them. */
export type Sight = {
  now: number
  x: number
  y: number
  /** Whether the window is visible and has the focus. */
  isWatched: boolean
}

/** How long buttons must be in sight, at the same place, before they work. */
export const SETTLE_MS = 700

/**
 * Decides whether a press on a confirmation was meant for it.
 *
 * A press counts when it began and ended on buttons that had been visible, still and in the focused
 * window for a while. This refuses a click that was already on its way when the buttons appeared,
 * moved or changed their meaning, a key that was held down, and the click that brings the window to the front.
 */
export class PressGuard {
  #since: number | null = null
  #x = Number.NaN
  #y = Number.NaN
  #press: boolean | null = null

  /** Records what is on screen now. Returns whether the buttons work. */
  look({ now, x, y, isWatched }: Sight): boolean {
    const hasMoved = Math.abs(x - this.#x) > 1 || Math.abs(y - this.#y) > 1
    this.#x = x
    this.#y = y
    if (!isWatched) this.#since = null
    else if (hasMoved || this.#since === null) this.#since = now
    return this.#since !== null && now - this.#since >= SETTLE_MS
  }

  /** Starts to wait again, because the buttons now stand for something else. */
  restart(): void {
    this.#since = null
    if (this.#press) this.#press = false
  }

  /** Records the beginning of a press with a pointer or a key. */
  begin(sight: Sight, isRepeat = false): void {
    const isReady = this.look(sight)
    this.#press = isReady && !isRepeat
  }

  /**
   * Ends a press.
   *
   * @param isPointer Whether a pointer made it. A press without any beginning is accepted only from
   *   assistive technology, which sends nothing else.
   * @returns Whether to carry it out.
   */
  end(sight: Sight, isPointer: boolean): boolean {
    const press = this.#press
    this.#press = null
    const isReady = this.look(sight)
    return isReady && (press ?? !isPointer)
  }
}
