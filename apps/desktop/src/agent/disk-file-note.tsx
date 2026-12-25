import * as React from "react"
import { WarningIcon } from "@phosphor-icons/react"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { findModel } from "./model-choice"
import type { ModelChoice } from "./source"
import { useLoaded } from "./use-loaded"

/** Says where files from this computer go when the message is sent. */
export function DiskFileNote({
  count,
  model,
}: {
  count: number
  model: ModelChoice | null
}) {
  const { source } = useChat()
  const read = React.useCallback(() => source.models(), [source])
  const [loaded, again] = useLoaded(read)
  React.useEffect(() => source.watchModels(again), [source, again])
  const provider = findModel(
    loaded.state === "ready" ? loaded.value : null,
    model
  )?.provider
  const isLocal = provider?.place === "this_computer"
  return (
    <p
      data-slot="disk-file-note"
      className="flex min-w-0 items-start gap-2 text-xs/5"
    >
      {!isLocal && (
        <WarningIcon
          aria-hidden="true"
          className="mt-0.75 size-3.5 shrink-0 text-warning"
        />
      )}
      <span className="min-w-0 wrap-anywhere">
        {provider
          ? a(isLocal ? "disk.staysHere" : "disk.leaves", {
              count,
              provider: provider.name,
              address: provider.address,
            })
          : a("disk.leavesSomewhere", { count })}
      </span>
    </p>
  )
}
