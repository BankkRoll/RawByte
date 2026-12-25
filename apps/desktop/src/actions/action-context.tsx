import * as React from "react"

import type { ActionId } from "./actions"
import type { Bindings } from "./bindings"

type ActionContextValue = {
  bindings: Bindings
  setBindings: (bindings: Bindings) => void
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
 * Reads the shared actions.
 *
 * @throws {Error} When the component is outside the app frame.
 */
export function useActions(): ActionContextValue {
  const context = React.useContext(ActionContext)
  if (!context) throw new Error("useActions needs an ActionContext above it")
  return context
}
