import * as React from "react"

import { reasonOf } from "./chat-context"

/** Something that is read from the engine. */
export type Loaded<T> =
  | { state: "loading" }
  | { state: "ready"; value: T }
  | { state: "failed"; reason: string }

/**
 * Reads something, and reads it again when `read` changes. An answer that arrives after a newer
 * question is dropped. The last value stays visible in the meantime.
 *
 * @param read Keep it stable with `useCallback`.
 */
export function useLoaded<T>(read: () => Promise<T>): [Loaded<T>, () => void] {
  const [loaded, setLoaded] = React.useState<Loaded<T>>({ state: "loading" })
  const [round, setRound] = React.useState(0)
  React.useEffect(() => {
    let isCurrent = true
    read().then(
      (value) => {
        if (isCurrent) setLoaded({ state: "ready", value })
      },
      (error: unknown) => {
        if (isCurrent) setLoaded({ state: "failed", reason: reasonOf(error) })
      }
    )
    return () => {
      isCurrent = false
    }
  }, [read, round])
  const again = React.useCallback(() => setRound((old) => old + 1), [])
  return [loaded, again]
}
