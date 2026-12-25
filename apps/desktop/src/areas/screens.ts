/** Screens that are loaded when somebody opens them, so that the window itself appears sooner. */
import * as React from "react"

const loadTraffic = () => import("@/traffic/traffic-screen")
const loadDecoder = () => import("@/decoder/decoder-screen")

/** Shows the traffic of the open project. */
export const TrafficScreen = React.lazy(async () => ({
  default: (await loadTraffic()).TrafficScreen,
}))

/** Transforms values step by step. */
export const DecoderScreen = React.lazy(async () => ({
  default: (await loadDecoder()).DecoderScreen,
}))

/** How long the window has for itself before anything else is loaded. */
const PRELOAD_AFTER_MS = 1_000

/** Loads the screens once the window is there, so that opening one shows no loading state. */
export function usePreloadedScreens(): void {
  React.useEffect(() => {
    const timer = setTimeout(() => {
      for (const load of [loadTraffic, loadDecoder]) {
        // Opening the screen loads it again and reports the failure where it matters.
        load().catch(() => undefined)
      }
    }, PRELOAD_AFTER_MS)
    return () => clearTimeout(timer)
  }, [])
}
