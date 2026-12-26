/** The proxy of the open project, shared by the frame, Traffic, Intercept and the settings. */
import * as React from "react"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { toast } from "sonner"

import { f, type FrameTextKey } from "@/messages/capture-frame"

import type { CaptureSource, Decided } from "./source"
import type { CaptureStore, CaptureView } from "./store"

const CaptureContext = React.createContext<CaptureStore | null>(null)

const SourceContext = React.createContext<CaptureSource | null>(null)

/**
 * Reads the way to the proxy itself, which is there before anything is known about it. Stopping all
 * traffic must not wait for more.
 */
export function useCaptureSource(): CaptureSource | null {
  return React.useContext(SourceContext)
}

/** Reads the proxy of the open project, or null while there is no project or no engine. */
export function useCapture(): CaptureStore | null {
  return React.useContext(CaptureContext)
}

const nothing = () => () => undefined
const none = () => null

/** Reads what is known about the proxy, and draws again when it changes. */
export function useCaptureView(store: CaptureStore): CaptureView
export function useCaptureView(store: CaptureStore | null): CaptureView | null
export function useCaptureView(store: CaptureStore | null): CaptureView | null {
  return React.useSyncExternalStore(
    store?.subscribe ?? nothing,
    store?.get ?? none
  )
}

/** Follows the proxy of one source. */
export function CaptureProvider({
  source,
  children,
}: {
  source: CaptureSource | null
  children: React.ReactNode
}) {
  const [store, setStore] = React.useState<CaptureStore | null>(null)
  React.useEffect(() => {
    if (source === null) return
    let opened: CaptureStore | null = null
    let isOver = false
    // Loaded after the first screen, because the window has to appear first.
    import("./store").then(
      ({ CaptureStore: Store }) => {
        if (isOver) return
        opened = new Store(source)
        opened.start()
        setStore(opened)
      },
      (error: unknown) => reportFailure("failed.load", error)
    )
    return () => {
      isOver = true
      opened?.dispose()
      setStore(null)
    }
  }, [source])
  return (
    <SourceContext value={source}>
      <CaptureContext value={store}>{children}</CaptureContext>
    </SourceContext>
  )
}

/** Says that something did not work, and why. */
export function reportFailure(title: FrameTextKey, error: unknown): void {
  toast.error(f(title), {
    id: title,
    description: inert(error instanceof Error ? error.message : String(error)),
  })
}

/** Runs a decision, and says when it failed or came too late. */
export async function decide(
  work: Promise<Decided | null | undefined>
): Promise<void> {
  try {
    const done = await work
    if (done && done.gone > 0) {
      toast.warning(f("gone.title"), {
        id: "gone",
        description: f("gone.text"),
      })
    }
  } catch (error) {
    reportFailure("failed.decide", error)
  }
}
