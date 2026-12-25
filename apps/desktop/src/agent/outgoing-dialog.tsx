import * as React from "react"
import { SafeCode } from "@rawbyte/ui/components/ai/safe-code"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"

import { a } from "@/messages/agent"
import { LoadingState } from "@/states/screen-states"

import { useChat } from "./chat-context"
import { tokens, whole } from "./format"
import type { ConversationId, MessageDraft, OutgoingPreview } from "./source"
import { useLoaded } from "./use-loaded"

/** Shows exactly what a message would send, after secrets were taken out. */
export function OutgoingDialog({
  id,
  draft,
  reason,
  onSend,
  onClose,
  onFocusReturn,
}: {
  id: ConversationId
  draft: MessageDraft
  /** Why the message cannot be sent yet. */
  reason: string | undefined
  onSend: () => void
  onClose: () => void
  /** Puts the focus where the person goes on after closing. */
  onFocusReturn: () => void
}) {
  const { source } = useChat()
  const reasonId = React.useId()
  const read = React.useCallback(
    () => source.preview(id, draft),
    [source, id, draft]
  )
  const [loaded] = useLoaded(read)
  const preview = loaded.state === "ready" ? loaded.value : null
  return (
    <Dialog
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose()
      }}
    >
      <DialogContent
        className="flex max-h-[85dvh] flex-col sm:max-w-3xl"
        onCloseAutoFocus={(event) => {
          event.preventDefault()
          onFocusReturn()
        }}
      >
        <DialogHeader>
          <DialogTitle>
            {a(preview?.is_local ? "preview.titleLocal" : "preview.title")}
          </DialogTitle>
          <DialogDescription>
            {preview &&
              `${a(preview.is_local ? "preview.local" : "preview.remote", {
                destination: preview.destination,
              })} ${a("preview.tokens", { tokens: tokens(preview.tokens) })}.`}
          </DialogDescription>
        </DialogHeader>
        <div className="flex min-h-40 min-w-0 flex-1 flex-col gap-4 overflow-y-auto">
          {loaded.state === "loading" && (
            <LoadingState name={a("preview.loading")} />
          )}
          {loaded.state === "failed" && (
            <p role="alert" className="text-xs/5 text-destructive">
              {a("preview.failed", { reason: loaded.reason })}
            </p>
          )}
          {preview && <Sections preview={preview} />}
        </div>
        {reason !== undefined && (
          <p id={reasonId} className="text-xs/5 text-muted-foreground">
            {reason}
          </p>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {a("preview.close")}
          </Button>
          <Button
            disabled={reason !== undefined || preview === null}
            aria-describedby={reason === undefined ? undefined : reasonId}
            onClick={onSend}
          >
            {a("preview.send")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Sections({ preview }: { preview: OutgoingPreview }) {
  return preview.sections.map(({ title, text, removed }, index) => (
    <section key={index} className="flex min-w-0 flex-col gap-1 text-xs/5">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4">
        <h3 className="font-medium">{title}</h3>
        <p className="text-2xs text-muted-foreground">
          {removed.length === 0
            ? a("preview.nothingRemoved")
            : a("preview.removed", {
                list: removed
                  .map(({ kind, count }) => `${kind} (${whole(count)})`)
                  .join(", "),
              })}
        </p>
      </div>
      <SafeCode text={text.untrusted_content} />
    </section>
  ))
}
