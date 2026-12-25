import * as React from "react"

import { PressGuard, type Sight } from "@rawbyte/ui/lib/press-guard"

const LOOK_EVERY_MS = 100

function sightOf(element: HTMLElement): Sight {
  const { left, top } = element.getBoundingClientRect()
  return {
    now: performance.now(),
    x: left,
    y: top,
    isWatched: document.visibilityState === "visible" && document.hasFocus(),
  }
}

/**
 * Makes a row of buttons answer only to deliberate presses. See {@link PressGuard}.
 *
 * @param subject What the buttons decide about. When it changes, they have to settle again.
 * @returns A ref for the row, whether its buttons work now, and the handlers of one button.
 */
export function useDeliberatePress<Row extends HTMLElement>(subject = "") {
  const row = React.useRef<Row>(null)
  const [guard] = React.useState(() => new PressGuard())
  const [readyFor, setReadyFor] = React.useState<string | null>(null)

  // Before the new meaning is painted, so that no press can fall in between.
  React.useLayoutEffect(() => guard.restart(), [guard, subject])

  React.useEffect(() => {
    const look = () => {
      if (!row.current) return
      setReadyFor(guard.look(sightOf(row.current)) ? subject : null)
    }
    look()
    const timer = setInterval(look, LOOK_EVERY_MS)
    window.addEventListener("blur", look)
    document.addEventListener("visibilitychange", look)
    return () => {
      clearInterval(timer)
      window.removeEventListener("blur", look)
      document.removeEventListener("visibilitychange", look)
    }
  }, [guard, subject])

  const begin = (isRepeat: boolean) => {
    if (row.current) guard.begin(sightOf(row.current), isRepeat)
  }
  const press = (run: () => void) => ({
    onPointerDown: () => begin(false),
    onKeyDown: (event: React.KeyboardEvent) => {
      if (event.key === "Enter" || event.key === " ") begin(event.repeat)
    },
    onClick: (event: React.MouseEvent) => {
      if (row.current && guard.end(sightOf(row.current), event.detail > 0)) {
        run()
      }
    },
  })
  return { row, isReady: readyFor === subject, press }
}
