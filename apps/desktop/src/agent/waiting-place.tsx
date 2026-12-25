import * as React from "react"
import { cn } from "cn"

import type { Place } from "./waiting"

const SCROLL_AREA = "[data-slot=conversation] > [role=region]"

/**
 * Puts a question into the conversation, on the side where the pointer is not. Give it the
 * identifier of the question as its key, so that the side is chosen once for each.
 *
 * It takes room from the conversation and covers nothing. At the top the conversation is scrolled by
 * the same distance, so that the text under the eyes of the reader stays where it is.
 *
 * @param props.isHidden Keeps it, with everything that was entered, while something else is asked.
 */
export function WaitingPlace({
  choosePlace,
  isHidden = false,
  children,
}: {
  choosePlace: () => Place
  isHidden?: boolean
  children: React.ReactNode
}) {
  const [{ side, share }] = React.useState(choosePlace)
  const place = React.useRef<HTMLDivElement>(null)

  React.useLayoutEffect(() => {
    const element = place.current
    const area = element?.parentElement?.querySelector(SCROLL_AREA)
    if (side !== "top" || !element || !area) return
    let height = 0
    const follow = () => {
      const next = element.offsetHeight
      area.scrollTop += next - height
      height = next
    }
    follow()
    const observer = new ResizeObserver(follow)
    observer.observe(element)
    return () => {
      observer.disconnect()
      area.scrollTop -= height
    }
  }, [side])

  return (
    <div
      ref={place}
      data-slot="waiting-place"
      data-side={side}
      hidden={isHidden}
      className={cn(
        "z-10 flex min-h-0 shrink-0 flex-col overflow-y-auto bg-background",
        side === "top" && "order-first",
        isHidden && "hidden"
      )}
      style={{ maxHeight: `${Math.round(share * 100)}%` }}
    >
      {children}
    </div>
  )
}
