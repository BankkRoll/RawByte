import type * as React from "react"

/** Reasoning that arrived in several steps, in order. */
export function ChainOfThought({ children }: { children: React.ReactNode }) {
  return (
    <ol data-slot="chain-of-thought" className="flex flex-col gap-3">
      {children}
    </ol>
  )
}

/** One step with its own title. */
export function ChainOfThoughtStep({
  title,
  children,
}: {
  title?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <li className="relative flex min-w-0 flex-col gap-1 before:absolute before:top-2 before:-left-4.75 before:size-1.5 before:bg-muted-foreground">
      {title !== undefined && (
        <p className="text-xs/5 font-medium text-foreground">{title}</p>
      )}
      {children}
    </li>
  )
}
