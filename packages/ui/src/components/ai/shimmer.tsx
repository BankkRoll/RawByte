import type * as React from "react"

/** Text of something that still runs. Without motion it is ordinary text. */
export function Shimmer({ children }: { children: React.ReactNode }) {
  return (
    <span data-slot="shimmer" className="shimmer motion-reduce:shimmer-none">
      {children}
    </span>
  )
}
