import type * as React from "react"
import { ListChecksIcon } from "@phosphor-icons/react"

/**
 * What the agent intends to do, with its budget and the decision about it.
 *
 * @param props.status The state in words, such as "Waiting for approval".
 * @param props.budget Most that the plan may use.
 * @param props.actions Buttons, only while a decision is open.
 * @param props.notice Stands above the steps, such as that they have changed.
 */
export function Plan({
  title,
  version,
  status,
  budget,
  actions,
  notice,
  children,
}: {
  title: React.ReactNode
  version: string
  status: React.ReactNode
  budget: React.ReactNode
  actions?: React.ReactNode
  notice?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <section
      data-slot="plan"
      className="min-w-0 border bg-background text-xs/5"
    >
      <header className="flex min-w-0 items-start gap-2 border-b px-2 py-1.5">
        <ListChecksIcon className="mt-0.75 size-3.5 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 font-medium wrap-anywhere">
          {title}
        </span>
        <span className="shrink-0 text-2xs/5 text-muted-foreground">
          {version}
        </span>
      </header>
      {notice}
      <div className="py-1">{children}</div>
      <footer className="flex flex-col gap-2 border-t px-2 py-1.5">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
          {status}
          {budget}
        </div>
        {actions}
      </footer>
    </section>
  )
}
