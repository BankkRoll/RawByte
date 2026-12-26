import * as React from "react"
import { Badge } from "@rawbyte/ui/components/badge"
import { MessageViewer } from "@rawbyte/ui/components/message-viewer"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { r } from "@/messages/replay"
import { EmptyState, LoadingState } from "@/states/screen-states"
import { copyBytes } from "@/traffic/clipboard"
import { formatCount } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"

import type { Check, UsedVariable } from "./source"
import type { CheckState } from "./tab-work"

/** Shows the message as the engine would send it, with labels in place of secrets. */
export function SentPreview({ check }: { check: CheckState }) {
  if (check.isLoading) return <LoadingState name={r("request.loading")} />
  // The line about the scope already says why there is no answer.
  if (!check.value) return null
  return <Preview check={check.value} />
}

function Preview({ check }: { check: Check }) {
  const { message, added_headers, variables } = check
  const shown = React.useMemo(
    () =>
      message && {
        bytes: message.bytes,
        headLength: message.bytes.length,
        charset: "utf-8" as const,
      },
    [message]
  )
  const hasSecret = variables.some(({ is_secret }) => is_secret)
  return (
    <div className="flex size-full min-h-0 flex-col">
      {hasSecret && <Notice>{r("preview.labels")}</Notice>}
      {added_headers.length > 0 && (
        <Notice>
          {r("preview.added", {
            names: inert(added_headers.join(", "), 300),
          })}
        </Notice>
      )}
      {variables.length > 0 && <Variables variables={variables} />}
      <div className="min-h-0 flex-1">
        {message && shown ? (
          <MessageViewer
            label={r("preview.label")}
            message={shown}
            matches={message.marks}
            isWrapped
            showHidden
            onCopy={(bytes) => void copyBytes(bytes, "text")}
          />
        ) : (
          <EmptyState
            title={r("request.preview")}
            description={r("preview.missing")}
          />
        )}
      </div>
      {message && message.marks.length > 0 && (
        <p className="shrink-0 border-t px-2 py-1 text-2xs/4 text-muted-foreground">
          {r("preview.marks", { count: formatCount(message.marks.length) })}
        </p>
      )}
    </div>
  )
}

function Variables({ variables }: { variables: readonly UsedVariable[] }) {
  return (
    <ul
      aria-label={r("preview.variables")}
      className="max-h-32 shrink-0 overflow-y-auto border-b px-2 py-1 text-2xs/4"
    >
      {variables.map(({ text, state, source, is_secret }, index) => (
        <li key={index} className="flex flex-wrap items-center gap-x-2">
          <span className="min-w-0 wrap-anywhere">
            <UntrustedText text={`{{${text}}}`} limit={200} />
          </span>
          {is_secret && (
            <Badge variant="outline" className="h-4 px-1">
              {r("preview.secret")}
            </Badge>
          )}
          {state !== "ready" && (
            <span className="text-destructive">
              {r(
                state === "missing"
                  ? "preview.stateMissing"
                  : "preview.stateBroken"
              )}
            </span>
          )}
          <span className="min-w-0 wrap-anywhere text-muted-foreground">
            <UntrustedText text={source} limit={300} />
          </span>
        </li>
      ))}
    </ul>
  )
}
