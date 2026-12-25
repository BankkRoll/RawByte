/** Which chord runs which action, and the rules for changing that. */
import {
  type Action,
  type ActionId,
  ACTIONS,
  defaultChord,
  STOP_ACTION,
} from "./actions.ts"
import { type Chord, isReserved, type Platform, typesText } from "./chords.ts"

/** The current shortcut of every action. Null means that it has none. */
export type Bindings = ReadonlyMap<ActionId, Chord | null>

/** The outcome of a change. Every result except `changed` leaves the shortcuts as they were. */
export type RebindResult =
  | { status: "changed"; bindings: Bindings }
  /** Another action already uses the chord. */
  | { status: "conflict"; with: ActionId }
  /** The operating system takes the chord before the app sees it. */
  | { status: "reserved" }
  /** The chord would type text, and this action also works while typing. */
  | { status: "types-text" }
  /** The stop shortcut can never be removed. */
  | { status: "required" }

/** Returns the built-in shortcuts for one system. */
export function defaultBindings(platform: Platform): Bindings {
  return new Map(
    ACTIONS.map((action) => [action.id, defaultChord(action, platform)])
  )
}

/** Finds the action that a chord runs. */
export function actionFor(bindings: Bindings, chord: Chord): ActionId | null {
  for (const [id, bound] of bindings) if (bound === chord) return id
  return null
}

/** Lists every chord that more than one action uses. */
export function findConflicts(
  bindings: Bindings
): { chord: Chord; actions: ActionId[] }[] {
  const users = new Map<Chord, ActionId[]>()
  for (const [id, chord] of bindings) {
    if (chord !== null) users.set(chord, [...(users.get(chord) ?? []), id])
  }
  return [...users]
    .filter(([, actions]) => actions.length > 1)
    .map(([chord, actions]) => ({ chord, actions }))
}

/**
 * Gives an action another shortcut, or none.
 *
 * @param bindings The current shortcuts. They are not modified.
 * @param action The action to change.
 * @param chord The new chord, or null to remove the shortcut.
 * @param platform The system the app runs on.
 */
export function rebind(
  bindings: Bindings,
  action: Action,
  chord: Chord | null,
  platform: Platform
): RebindResult {
  if (chord === null) {
    if (action.id === STOP_ACTION) return { status: "required" }
  } else {
    if (isReserved(chord, platform)) return { status: "reserved" }
    if (typesText(chord) && (action.when ?? "anywhere") === "anywhere") {
      return { status: "types-text" }
    }
    const user = actionFor(bindings, chord)
    if (user !== null && user !== action.id) {
      return { status: "conflict", with: user }
    }
  }
  return {
    status: "changed",
    bindings: new Map(bindings).set(action.id, chord),
  }
}
