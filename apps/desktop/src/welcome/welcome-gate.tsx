import * as React from "react"

import { hasAccepted, type WelcomeState } from "./state"
import { webviewStore, type WelcomeStore } from "./store"
import type { Destination } from "./welcome"

// Every later start goes on without it, so it stays out of what the window loads first.
const Welcome = React.lazy(async () => ({
  default: (await import("./welcome")).Welcome,
}))

/**
 * Shows the first start until it is finished, and the app afterwards. When the terms or the privacy
 * policy changed since then, it asks for them again.
 *
 * The app is not on the page before that. So nothing behind the first start can take the focus or a
 * shortcut, and nothing is announced twice.
 *
 * @param props.children Draws the app, opened at the given place.
 */
export function WelcomeGate({
  store = webviewStore,
  children,
}: {
  store?: WelcomeStore
  children: (destination: Destination) => React.ReactNode
}) {
  const [state, setState] = React.useState(store.load)
  const [destination, setDestination] = React.useState<Destination | null>(
    () => (state.isFinished && hasAccepted(state) ? "app" : null)
  )
  const [hasSaveFailed, setHasSaveFailed] = React.useState(false)

  if (destination) return children(destination)
  return (
    <React.Suspense fallback={null}>
      <Welcome
        state={state}
        hasSaveFailed={hasSaveFailed}
        onChange={(next: WelcomeState) => {
          setState(next)
          store.save(next).then(
            () => setHasSaveFailed(false),
            () => setHasSaveFailed(true)
          )
        }}
        onDone={setDestination}
      />
    </React.Suspense>
  )
}
