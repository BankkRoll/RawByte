import * as React from "react"

/**
 * How much room the window has, in steps that change the frame.
 *
 * `zoomed` is below the smallest window, so only zooming in reaches it.
 */
export type WindowSize = "zoomed" | "compact" | "overlay" | "standard" | "wide"

/** Sorts a window width into its step. */
export function windowSizeOf(width: number): WindowSize {
  if (width < 960) return "zoomed"
  if (width < 1050) return "compact"
  if (width < 1200) return "overlay"
  return width < 1600 ? "standard" : "wide"
}

function subscribe(onChange: () => void) {
  window.addEventListener("resize", onChange)
  return () => window.removeEventListener("resize", onChange)
}

/** Follows the width of the window. It changes only when a step is crossed. */
export function useWindowSize(): WindowSize {
  return React.useSyncExternalStore(subscribe, () =>
    windowSizeOf(window.innerWidth)
  )
}
