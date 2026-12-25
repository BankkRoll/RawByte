import type * as React from "react"

/**
 * A draft that a person can take over: a request, a finding, a report, a rule or a Flow.
 *
 * @param props.kind What it is, in words.
 */
export function Artifact({
  kind,
  title,
  version,
  actions,
  children,
}: {
  kind: string
  title: React.ReactNode
  version: string
  actions: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <section
      data-slot="artifact"
      className="min-w-0 border bg-background text-xs/5"
    >
      <header className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 px-2 py-1">
        <span className="text-2xs text-muted-foreground">{kind}</span>
        <span className="min-w-24 flex-1 truncate font-medium">{title}</span>
        <span className="text-2xs text-muted-foreground">{version}</span>
        {actions}
      </header>
      <div className="*:data-[slot=code-block]:border-x-0 *:data-[slot=code-block]:border-b-0">
        {children}
      </div>
    </section>
  )
}
