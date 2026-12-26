/** The open requests, which outlive the tab of the screen, and the way for other screens in. */
import * as React from "react"

import type { ReplaySource } from "./source"
import { type ReplayState, ReplayStore } from "./store"
import type { TabState, TabWork } from "./tab-work"

const ReplayContext = React.createContext<ReplayStore | null>(null)

/** Reads the open requests, or null while no engine can send any. */
export function useReplay(): ReplayStore | null {
  return React.useContext(ReplayContext)
}

/** Reads the list, and draws again when it changes. */
export function useReplayState(store: ReplayStore): ReplayState {
  return React.useSyncExternalStore(store.subscribe, store.get)
}

/** Reads the work on one request, and draws again when it changes. */
export function useTabState(work: TabWork): TabState {
  return React.useSyncExternalStore(work.subscribe, work.get)
}

const NOTHING = () => () => undefined

/** Reads the work on the open request, or null while none is open. */
export function useOpenTabState(work: TabWork | null): TabState | null {
  return React.useSyncExternalStore(
    work?.subscribe ?? NOTHING,
    () => work?.get() ?? null
  )
}

/** Holds the requests of one source. */
export function ReplayProvider({
  source,
  children,
}: {
  source: ReplaySource | null
  children: React.ReactNode
}) {
  const store = React.useMemo(
    () => (source === null ? null : new ReplayStore(source)),
    [source]
  )
  React.useEffect(() => {
    if (!store) return
    store.start()
    const flush = () => store.flush()
    // The window can close without another chance to store what was typed last.
    window.addEventListener("pagehide", flush)
    window.addEventListener("blur", flush)
    return () => {
      window.removeEventListener("pagehide", flush)
      window.removeEventListener("blur", flush)
      store.dispose()
    }
  }, [store])
  return <ReplayContext value={store}>{children}</ReplayContext>
}
