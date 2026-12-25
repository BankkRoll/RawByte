import type { ActionId } from "./actions"

/** How the screen in view carries out an action. */
export type ScreenAction = {
  run: () => void
  /** Why it cannot run now, ready to display. */
  reason?: string | undefined
}

/** The actions that one screen carries out. */
export type ScreenActionMap = Partial<Readonly<Record<ActionId, ScreenAction>>>

/**
 * Lets the open screens carry out actions of the shared list.
 *
 * A screen offers its actions while it is in view. Palette, shortcuts, toolbars and menus then run
 * them through the same list as everything else.
 */
export class ScreenActions {
  readonly #screens = new Map<string, ScreenActionMap>()
  readonly #listeners = new Set<() => void>()
  #version = 0

  /** Finds an action. One that can run wins, and then the one that came last. */
  find(id: ActionId): ScreenAction | undefined {
    const offers = [...this.#screens.values()].flatMap(
      (actions) => actions[id] ?? []
    )
    return (
      offers.findLast(({ reason }) => reason === undefined) ?? offers.at(-1)
    )
  }

  /** Offers the actions of a screen, or replaces the ones it offered before. */
  offer(screen: string, actions: ScreenActionMap): void {
    const before = this.#screens.get(screen)
    this.#screens.set(screen, actions)
    if (!before || !hasSameReasons(before, actions)) this.#tell()
  }

  /** Takes back everything that a screen offered. */
  withdraw(screen: string): void {
    if (this.#screens.delete(screen)) this.#tell()
  }

  /** Hears when an action becomes available or gets another reason. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /** Changes with every change that can be seen. */
  readonly getVersion = (): number => this.#version

  #tell(): void {
    this.#version += 1
    for (const listener of this.#listeners) listener()
  }
}

function hasSameReasons(left: ScreenActionMap, right: ScreenActionMap) {
  const entries = Object.entries(right)
  const before = new Map(Object.entries(left))
  return (
    entries.length === before.size &&
    entries.every(([id, { reason }]) => {
      const old = before.get(id)
      return old !== undefined && old.reason === reason
    })
  )
}
