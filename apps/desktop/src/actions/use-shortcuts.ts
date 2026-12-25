import * as React from "react"

import { PLATFORM } from "@/platform/platform"

import { type ActionId, ACTIONS, STOP_ACTION } from "./actions"
import { actionFor, type Bindings } from "./bindings"
import { chordOf } from "./chords"

/** Marks the control that records a new shortcut, so that the keys do not also run something. */
export const RECORDS_KEYS = "data-records-keys"

function isTypingIn(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      target.closest("input, textarea, select") !== null)
  )
}

const hasOpenDialog = () =>
  document.querySelector(
    ':is([role="dialog"], [role="alertdialog"])[data-state="open"]'
  ) !== null

/**
 * Runs actions from the keyboard, anywhere in the window.
 *
 * @param bindings The current shortcuts.
 * @param isInterceptOpen Whether the intercept queue is on screen.
 * @param run Carries out an action, or explains why it cannot run.
 */
export function useShortcuts(
  bindings: Bindings,
  isInterceptOpen: boolean,
  run: (id: ActionId) => void
): void {
  const handle = React.useEffectEvent((event: KeyboardEvent) => {
    const { target } = event
    if (target instanceof Element && target.closest(`[${RECORDS_KEYS}]`)) return
    const chord = chordOf(event, PLATFORM)
    const id = chord === null ? null : actionFor(bindings, chord)
    if (id === null) return
    const when = ACTIONS.find((action) => action.id === id)?.when ?? "anywhere"
    if (when !== "anywhere" && isTypingIn(target)) return
    if (when === "intercept-queue" && !isInterceptOpen) return
    // Behind a dialog, only stopping traffic and closing the palette still make sense.
    if (id !== STOP_ACTION && id !== "view.palette" && hasOpenDialog()) return
    event.preventDefault()
    if (!event.repeat) run(id)
  })

  React.useEffect(() => {
    const listener = (event: KeyboardEvent) => handle(event)
    window.addEventListener("keydown", listener, { capture: true })
    return () =>
      window.removeEventListener("keydown", listener, { capture: true })
  }, [])
}
