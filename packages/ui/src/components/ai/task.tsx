import type * as React from "react"
import {
  CheckIcon,
  CircleDashedIcon,
  CircleNotchIcon,
  PencilSimpleIcon,
  ProhibitIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"

/** The state of a task or of a step in a plan. */
export type TaskState = "waiting" | "running" | "done" | "blocked" | "changed"

const LOOK = {
  waiting: { icon: CircleDashedIcon, tone: "text-muted-foreground" },
  running: {
    icon: CircleNotchIcon,
    tone: "text-foreground motion-safe:animate-spin",
  },
  done: { icon: CheckIcon, tone: "text-success" },
  blocked: { icon: ProhibitIcon, tone: "text-destructive" },
  changed: { icon: PencilSimpleIcon, tone: "text-warning" },
} as const

/** Shows a state with a shape as well as a color. */
export function TaskIcon({ state }: { state: TaskState }) {
  const { icon: StateIcon, tone } = LOOK[state]
  return (
    <StateIcon aria-hidden="true" className={cn("size-3.5 shrink-0", tone)} />
  )
}

/** Tasks in order. */
export function TaskList({ className, ...props }: React.ComponentProps<"ol">) {
  return (
    <ol
      data-slot="task-list"
      className={cn("flex min-w-0 flex-col", className)}
      {...props}
    />
  )
}

/**
 * One task.
 *
 * @param props.stateName The state in words.
 * @param props.note Why it is blocked or was changed.
 */
export function TaskItem({
  state,
  stateName,
  note,
  children,
}: {
  state: TaskState
  stateName: string
  note?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <li data-state={state} className="flex min-w-0 gap-2 px-2 py-1 text-xs/5">
      <span className="flex h-5 items-center">
        <TaskIcon state={state} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col wrap-anywhere">
        <span className={state === "waiting" ? "text-muted-foreground" : ""}>
          {children}
        </span>
        {note !== undefined && (
          <span className="text-2xs text-muted-foreground">{note}</span>
        )}
      </span>
      <span className="shrink-0 text-2xs/5 text-muted-foreground">
        {stateName}
      </span>
    </li>
  )
}
