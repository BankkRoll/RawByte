import type * as React from "react"
import { BrainIcon } from "@phosphor-icons/react"

import { Disclosure } from "@rawbyte/ui/components/ai/disclosure"
import { Shimmer } from "@rawbyte/ui/components/ai/shimmer"

/**
 * What a model thought before it answered. Closed until someone wants to read it.
 *
 * @param props.summary Such as "Thought for 12 s".
 */
export function Reasoning({
  summary,
  isRunning = false,
  children,
  ...props
}: Omit<React.ComponentProps<typeof Disclosure>, "icon" | "summary"> & {
  summary: string
  isRunning?: boolean
}) {
  return (
    <Disclosure
      data-slot="reasoning"
      icon={<BrainIcon className="size-3.5 shrink-0 text-muted-foreground" />}
      summary={
        <span className="text-muted-foreground">
          {isRunning ? <Shimmer>{summary}</Shimmer> : summary}
        </span>
      }
      {...props}
    >
      <div className="ml-1.25 border-l py-1 pl-4 text-muted-foreground">
        {children}
      </div>
    </Disclosure>
  )
}
