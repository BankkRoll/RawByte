import * as React from "react"
import { cn } from "cn"

import type { Place, Waiting } from "./waiting"
import { WaitingDock } from "./waiting-dock"

/**
 * Puts a waiting thing where the pointer is not. Give it the identifier of that thing as its key, so
 * that the place is chosen once for each.
 *
 * At the bottom it takes room from the conversation, so that the newest text stays readable. At the
 * top it lies over older text, because pushing the text down would move what is being read.
 */
export function WaitingPlace({
  waiting,
  choosePlace,
  ref,
}: {
  waiting: Waiting
  choosePlace: () => Place
  ref: React.Ref<HTMLElement>
}) {
  const [{ side, share }] = React.useState(choosePlace)
  return (
    <div
      data-slot="waiting-place"
      data-side={side}
      className={cn(
        "z-10 flex min-h-0 flex-col bg-background",
        side === "top" ? "absolute inset-x-0 top-0" : "shrink-0"
      )}
      style={{ maxHeight: `${Math.round(share * 100)}%` }}
    >
      <WaitingDock ref={ref} waiting={waiting} />
    </div>
  )
}
