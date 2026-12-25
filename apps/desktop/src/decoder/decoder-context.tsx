/** The work in the Decoder that outlives its tab, and the way for other screens to send bytes there. */
import * as React from "react"

import type { DecoderSource } from "./source"
import { type DecoderState, DecoderStore } from "./store"

const DecoderContext = React.createContext<DecoderStore | null>(null)

/** Reads the work in the Decoder, or null while no engine can run transforms. */
export function useDecoder(): DecoderStore | null {
  return React.useContext(DecoderContext)
}

/** Reads the state of the work, and draws again when it changes. */
export function useDecoderState(store: DecoderStore): DecoderState {
  return React.useSyncExternalStore(store.subscribe, store.get)
}

/** Holds the work for one source. */
export function DecoderProvider({
  source,
  children,
}: {
  source: DecoderSource | null
  children: React.ReactNode
}) {
  const store = React.useMemo(
    () => (source === null ? null : new DecoderStore(source)),
    [source]
  )
  React.useEffect(() => () => store?.dispose(), [store])
  return <DecoderContext value={store}>{children}</DecoderContext>
}
