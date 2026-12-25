import * as React from "react"

import type { ActionId } from "./actions"
import type { Bindings } from "./bindings"
import type { ScreenActionMap, ScreenActions } from "./screen-actions"

type ActionContextValue = {
  bindings: Bindings
  setBindings: (bindings: Bindings) => void
  /** What the open screens carry out themselves. */
  screenActions: ScreenActions
  /** Runs an action, or shows why it cannot run. */
  run: (id: ActionId) => void
  /** The reason that an action cannot run, or undefined when it can. */
  reasonFor: (id: ActionId) => string | undefined
  /** The shortcut of an action, ready to display. */
  shortcutFor: (id: ActionId) => string | undefined
}

/** Shares the action list and its shortcuts with every control. */
export const ActionContext = React.createContext<ActionContextValue | null>(
  null
)

/**
 * Reads the shared actions, and draws again when one becomes available or unavailable.
 *
 * @throws {Error} When the component is outside the app frame.
 */
export function useActions(): ActionContextValue {
  const context = React.useContext(ActionContext)
  if (!context) throw new Error("useActions needs an ActionContext above it")
  const { subscribe, getVersion } = context.screenActions
  React.useSyncExternalStore(subscribe, getVersion)
  return context
}

/**
 * Offers the actions of a screen while it is in view.
 *
 * @param actions What the screen can do now, with the reason for what it cannot.
 */
export function useScreenActions(actions: ScreenActionMap): void {
  const screen = React.useId()
  const context = React.useContext(ActionContext)
  if (!context) throw new Error("useScreenActions needs an ActionContext")
  const { screenActions } = context
  React.useEffect(() => screenActions.offer(screen, actions))
  React.useEffect(
    () => () => screenActions.withdraw(screen),
    [screen, screenActions]
  )
}
