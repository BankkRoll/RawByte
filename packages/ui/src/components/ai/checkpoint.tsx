import type * as React from "react"
import { FlagIcon, GitBranchIcon } from "@phosphor-icons/react"

import { Button } from "@rawbyte/ui/components/button"

/** A place from which the conversation can go on in another direction. */
export function Checkpoint({
  name,
  branchLabel,
  onBranch,
}: {
  name: React.ReactNode
  branchLabel: string
  onBranch: () => void
}) {
  return (
    <div
      data-slot="checkpoint"
      className="flex min-w-0 items-center gap-2 text-2xs text-muted-foreground"
    >
      <FlagIcon aria-hidden="true" className="size-3.5 shrink-0" />
      <span className="max-w-full min-w-0 truncate">{name}</span>
      <span aria-hidden="true" className="h-px min-w-0 flex-1 bg-border" />
      <Button variant="ghost" size="sm" className="shrink-0" onClick={onBranch}>
        <GitBranchIcon />
        {branchLabel}
      </Button>
    </div>
  )
}
