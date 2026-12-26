import * as React from "react"

import { ApprovalView } from "@/approval/approval-view"
import type { OpenApproval } from "@/approval/source"
import { j } from "@/messages/projects"

import type { ProjectQuestions } from "./questions"

/**
 * Asks what waits in the open project, one question after the other, in the window itself.
 *
 * It takes no focus, because the person may be writing somewhere else.
 */
export function WaitingQuestions({ source }: { source: ProjectQuestions }) {
  const [items, setItems] = React.useState<readonly OpenApproval[]>([])
  React.useEffect(() => {
    let isCurrent = true
    let last = 0
    const read = () => {
      const number = (last += 1)
      source.waiting().then(
        (next) => {
          if (isCurrent && number === last) setItems(next)
        },
        // The last list stays. A question that is over says so when somebody answers it.
        () => undefined
      )
    }
    read()
    const stop = source.watch(read)
    return () => {
      isCurrent = false
      stop()
    }
  }, [source])

  const [first] = items
  if (!first) return null
  return (
    <section
      aria-label={j("questions.title", { count: items.length })}
      className="flex max-h-1/2 shrink-0 flex-col gap-1 border-b p-2"
    >
      <h2 role="status" className="shrink-0 text-xs/5 font-medium">
        {j("questions.title", { count: items.length })}
      </h2>
      <ApprovalView key={first.id} approval={first} source={source} />
    </section>
  )
}
