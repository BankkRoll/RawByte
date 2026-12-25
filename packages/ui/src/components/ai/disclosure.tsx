import type * as React from "react"
import { CaretRightIcon } from "@phosphor-icons/react"
import { cn } from "cn"

import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@rawbyte/ui/components/collapsible"

/**
 * One line that opens to its details. Reasoning, tools, tasks and sources all use it, so that they
 * look and work the same.
 *
 * @param props.summary The line. It should fit without wrapping.
 * @param props.end Kept visible at the end of the line, such as a duration.
 */
export function Disclosure({
  icon,
  summary,
  end,
  isBoxed = false,
  children,
  className,
  ...props
}: Omit<React.ComponentProps<typeof Collapsible>, "asChild"> & {
  icon?: React.ReactNode
  summary: React.ReactNode
  end?: React.ReactNode
  /** Draws a border, for something that stands by itself. */
  isBoxed?: boolean
}) {
  return (
    <Collapsible
      data-boxed={isBoxed || undefined}
      className={cn(
        "group/disclosure min-w-0 data-boxed:border data-boxed:bg-background",
        className
      )}
      {...props}
    >
      <CollapsibleTrigger className="group/trigger flex h-(--row-height) w-full min-w-0 cursor-pointer items-center gap-2 text-left text-xs/5 outline-none group-data-boxed/disclosure:px-2 hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset">
        <CaretRightIcon
          aria-hidden="true"
          className="size-3 shrink-0 text-muted-foreground group-aria-expanded/trigger:rotate-90"
        />
        {icon}
        <span className="min-w-0 flex-1 truncate">{summary}</span>
        {end !== undefined && (
          <span className="flex shrink-0 items-center gap-2 text-2xs text-muted-foreground tabular-nums">
            {end}
          </span>
        )}
      </CollapsibleTrigger>
      <CollapsibleContent className="group-data-boxed/disclosure:border-t">
        {children}
      </CollapsibleContent>
    </Collapsible>
  )
}
