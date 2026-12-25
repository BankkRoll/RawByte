import * as React from "react"
import { PaperclipIcon } from "@phosphor-icons/react"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { SourceIcon } from "@rawbyte/ui/components/ai/sources"
import { Button } from "@rawbyte/ui/components/button"
import {
  Command,
  CommandInput,
  CommandItem,
  CommandList,
} from "@rawbyte/ui/components/command"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@rawbyte/ui/components/popover"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { tokens } from "./format"
import type { Attachment } from "./source"
import { useDebounced } from "./use-debounced"
import { useLoaded } from "./use-loaded"

const KINDS = ["exchange", "finding", "file"] as const

/** Names an attachment, so that the same thing is attached once. */
export const attachmentKey = ({ kind, id }: Attachment) => `${kind}:${id}`

/** Picks requests, findings and files of the project. Nothing comes from outside of it. */
export function AttachMenu({
  attached,
  onToggle,
}: {
  attached: readonly Attachment[]
  onToggle: (attachment: Attachment) => void
}) {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={a("composer.attach")}
          title={a("composer.attach")}
        >
          <PaperclipIcon />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        side="top"
        aria-label={a("attach.title")}
        className="max-h-(--radix-popover-content-available-height) w-96 max-w-[calc(100vw-1rem)] gap-0 overflow-hidden p-0"
      >
        <AttachList attached={attached} onToggle={onToggle} />
      </PopoverContent>
    </Popover>
  )
}

function AttachList({
  attached,
  onToggle,
}: {
  attached: readonly Attachment[]
  onToggle: (attachment: Attachment) => void
}) {
  const { source } = useChat()
  const [kind, setKind] = React.useState<Attachment["kind"]>("exchange")
  const [text, setText] = React.useState("")
  const wanted = useDebounced(text.trim())
  const read = React.useCallback(
    () => source.attachable(kind, wanted),
    [source, kind, wanted]
  )
  const [loaded] = useLoaded(read)
  const chosen = new Set(attached.map(attachmentKey))
  const search = a("attach.search", {
    kind: a(`attach.${kind}`).toLowerCase(),
  })

  return (
    <>
      <div className="shrink-0 border-b p-2">
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          aria-label={a("attach.title")}
          value={kind}
          onValueChange={(value) => {
            const next = KINDS.find((candidate) => candidate === value)
            if (next) setKind(next)
          }}
        >
          {KINDS.map((candidate) => (
            <ToggleGroupItem key={candidate} value={candidate}>
              {a(`attach.${candidate}`)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      <Command
        label={a("attach.title")}
        shouldFilter={false}
        className="min-h-0 p-0"
      >
        <CommandInput
          placeholder={search}
          aria-label={search}
          value={text}
          onValueChange={setText}
        />
        <CommandList className="h-64 max-h-64">
          {loaded.state !== "ready" || loaded.value.length === 0 ? (
            <p role="status" className="p-3 text-xs/5 text-muted-foreground">
              {loaded.state === "failed"
                ? loaded.reason
                : a(
                    loaded.state === "loading"
                      ? "attach.loading"
                      : "attach.none"
                  )}
            </p>
          ) : (
            loaded.value.map((attachment) => (
              <CommandItem
                key={attachmentKey(attachment)}
                value={attachmentKey(attachment)}
                data-checked={chosen.has(attachmentKey(attachment))}
                onSelect={() => onToggle(attachment)}
              >
                <SourceIcon kind={attachment.kind} />
                <span className="min-w-0 flex-1 truncate">
                  <Prose text={attachment.label.untrusted_content} />
                </span>
                {attachment.tokens !== null && (
                  <span className="shrink-0 text-2xs text-muted-foreground tabular-nums">
                    {a("attach.tokens", { tokens: tokens(attachment.tokens) })}
                  </span>
                )}
              </CommandItem>
            ))
          )}
        </CommandList>
      </Command>
    </>
  )
}
