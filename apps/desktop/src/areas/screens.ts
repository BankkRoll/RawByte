/** Screens that are loaded when somebody opens them, so that the window itself appears sooner. */
import * as React from "react"

const loadTraffic = () => import("@/traffic/traffic-screen")
const loadProjects = () => import("@/projects/project-home")
const loadDecoder = () => import("@/decoder/decoder-screen")
const loadIntercept = () => import("@/capture/intercept-screen")
const loadReplay = () => import("@/replay/replay-screen")

/** Shows the traffic of the open project. */
export const TrafficScreen = React.lazy(async () => ({
  default: (await loadTraffic()).TrafficScreen,
}))

/** Holds traffic until the person decides about it. */
export const InterceptScreen = React.lazy(async () => ({
  default: (await loadIntercept()).InterceptScreen,
}))

/** Sends requests again and compares the answers. */
export const ReplayScreen = React.lazy(async () => ({
  default: (await loadReplay()).ReplayScreen,
}))

/** Lists the projects and what can be done with them. */
export const ProjectHome = React.lazy(async () => ({
  default: (await loadProjects()).ProjectHome,
}))

/** Stands where the open project would be. */
export const NoProject = React.lazy(async () => ({
  default: (await import("@/projects/no-project")).NoProject,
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
      for (const load of [
        loadTraffic,
        loadIntercept,
        loadReplay,
        loadDecoder,
        loadProjects,
      ]) {
        // Opening the screen loads it again and reports the failure where it matters.
        load().catch(() => undefined)
      }
    }, PRELOAD_AFTER_MS)
    return () => clearTimeout(timer)
  }, [])
}
