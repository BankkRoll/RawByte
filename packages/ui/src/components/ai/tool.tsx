import type * as React from "react"
import {
  CheckIcon,
  CircleNotchIcon,
  HandPalmIcon,
  ProhibitIcon,
  XIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"

import { Disclosure } from "@rawbyte/ui/components/ai/disclosure"

/** The state of one tool call. */
export type ToolState =
  "preparing" | "waiting" | "running" | "done" | "failed" | "declined"

const LOOK = {
  preparing: {
    icon: CircleNotchIcon,
    tone: "text-muted-foreground motion-safe:animate-spin",
  },
  waiting: { icon: HandPalmIcon, tone: "text-warning" },
  running: {
    icon: CircleNotchIcon,
    tone: "text-foreground motion-safe:animate-spin",
  },
  done: { icon: CheckIcon, tone: "text-success" },
  failed: { icon: XIcon, tone: "text-destructive" },
  declined: { icon: ProhibitIcon, tone: "text-muted-foreground" },
} as const

/**
 * One use of a tool, as one line that opens to its input and output.
 *
 * @param props.name The tool's own name.
 * @param props.stateName The state in words, for screen readers.
 */
export function Tool({
  state,
  stateName,
  name,
  sentence,
  duration,
  children,
  ...props
}: Omit<React.ComponentProps<typeof Disclosure>, "icon" | "summary" | "end"> & {
  state: ToolState
  stateName: string
  name: string
  sentence: string
  duration?: React.ReactNode
}) {
  const { icon: StateIcon, tone } = LOOK[state]
  return (
    <Disclosure
      data-slot="tool"
      data-state-name={state}
      icon={
        <StateIcon
          aria-hidden="true"
          className={cn("size-3.5 shrink-0", tone)}
        />
      }
      summary={
        <>
          <span className="sr-only">{stateName}: </span>
          {sentence}
          <span className="ml-2 text-2xs text-muted-foreground">{name}</span>
        </>
      }
      end={duration}
      {...props}
    >
      <div className="flex min-w-0 flex-col gap-2 border-t p-2">{children}</div>
    </Disclosure>
  )
}

/** Tool calls that follow each other, in one box. */
export function ToolGroup({
  className,
  ...props
}: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="tool-group"
      className={cn(
        "min-w-0 divide-y border bg-background *:data-[slot=tool]:[&>button]:px-2",
        className
      )}
      {...props}
    />
  )
}

/** A named part of a tool call, such as its input. */
export function ToolSection({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <h4 className="text-2xs font-medium text-muted-foreground">{title}</h4>
      {children}
    </div>
  )
}
