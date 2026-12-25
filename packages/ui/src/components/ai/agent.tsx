import type * as React from "react"
import { RobotIcon } from "@phosphor-icons/react"

import { Disclosure } from "@rawbyte/ui/components/ai/disclosure"
import { TaskIcon, type TaskState } from "@rawbyte/ui/components/ai/task"

/**
 * A second agent with one narrow job: its goal, its tools and what it may never do.
 *
 * @param props.lists Named lists, such as tools and limits.
 */
export function Agent({
  role,
  goal,
  state,
  stateName,
  end,
  lists,
}: {
  role: string
  goal: React.ReactNode
  state: TaskState
  stateName: string
  end?: React.ReactNode
  lists: readonly { title: string; entries: readonly string[] }[]
}) {
  return (
    <Disclosure
      isBoxed
      data-slot="agent"
      icon={
        <>
          <TaskIcon state={state} />
          <RobotIcon
            aria-hidden="true"
            className="size-3.5 shrink-0 text-muted-foreground"
          />
        </>
      }
      summary={
        <>
          <span className="sr-only">{stateName}: </span>
          <span className="font-medium">{role}</span>{" "}
          <span className="text-muted-foreground">{goal}</span>
        </>
      }
      end={end}
    >
      <div className="flex flex-col gap-2 p-2 text-xs/5">
        <p className="wrap-anywhere">{goal}</p>
        {lists.map(({ title, entries }) => (
          <div key={title}>
            <h4 className="text-2xs font-medium text-muted-foreground">
              {title}
            </h4>
            <ul className="flex flex-wrap gap-x-3">
              {entries.map((entry) => (
                <li key={entry}>{entry}</li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </Disclosure>
  )
}
