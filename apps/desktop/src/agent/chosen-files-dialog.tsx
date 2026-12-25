import { WarningIcon } from "@phosphor-icons/react"
import { SourceIcon } from "@rawbyte/ui/components/ai/sources"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { countHidden } from "@rawbyte/ui/lib/prose"

import { a } from "@/messages/agent"

import { DiskFileNote } from "./disk-file-note"
import { bytes } from "./format"
import type { Attachment, ChatSource, ChosenFile, ModelChoice } from "./source"

/** What came back from the file dialog of the system. */
export type Chosen = Awaited<ReturnType<ChatSource["chooseFiles"]>>

/** Returns why a file cannot go along, or null. */
export function problemOf(
  { problem, size_bytes }: ChosenFile,
  largest: number
): string | null {
  // The engine refuses such a file as well. This keeps its reason in the same place as the others.
  return (
    problem ??
    (size_bytes > largest ? a("disk.tooLarge", { most: bytes(largest) }) : null)
  )
}

/** Shows what the chosen files really are, before they become part of the message. */
export function ChosenFilesDialog({
  chosen: { files, largest_bytes },
  model,
  onAttach,
  onClose,
}: {
  chosen: Chosen
  model: ModelChoice | null
  onAttach: (attachments: Attachment[]) => void
  onClose: () => void
}) {
  const ready = files.filter((file) => problemOf(file, largest_bytes) === null)
  return (
    <Dialog
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose()
      }}
    >
      <DialogContent className="flex max-h-[85dvh] flex-col sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>{a("disk.title")}</DialogTitle>
          <DialogDescription>
            {a("disk.text", { most: bytes(largest_bytes) })}
          </DialogDescription>
        </DialogHeader>
        <ul className="min-h-0 min-w-0 divide-y overflow-y-auto border text-xs/5">
          {files.map((file) => (
            <FileRow
              key={file.id}
              file={file}
              problem={problemOf(file, largest_bytes)}
            />
          ))}
        </ul>
        {ready.length > 0 ? (
          <DiskFileNote count={ready.length} model={model} />
        ) : (
          <p className="text-xs/5">{a("disk.none")}</p>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {a("chat.cancel")}
          </Button>
          <Button
            disabled={ready.length === 0}
            onClick={() =>
              onAttach(
                ready.map(({ id, name, tokens }) => ({
                  kind: "disk_file",
                  id,
                  label: name,
                  tokens,
                }))
              )
            }
          >
            {a("disk.attach")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function FileRow({
  file,
  problem,
}: {
  file: ChosenFile
  problem: string | null
}) {
  const name = file.name.untrusted_content
  const warnings = [
    countHidden(name) > 0 && a("disk.hidden"),
    file.has_misleading_name && a("disk.misleading"),
  ].filter((warning) => warning !== false)
  return (
    <li className="flex min-w-0 items-start gap-2 px-2 py-1.5">
      <span className="flex h-5 items-center">
        <SourceIcon kind="disk_file" />
      </span>
      <div className="min-w-0 flex-1 wrap-anywhere">
        <p className="font-medium">
          <UntrustedText text={name} />
        </p>
        <p className="text-muted-foreground">
          {a("disk.facts", { type: file.type, size: bytes(file.size_bytes) })}
        </p>
        {warnings.map((warning) => (
          <p key={warning} className="flex items-start gap-1.5">
            <WarningIcon
              aria-hidden="true"
              className="mt-0.75 size-3.5 shrink-0 text-warning"
            />
            <span className="min-w-0">{warning}</span>
          </p>
        ))}
        {problem !== null && <p className="text-destructive">{problem}</p>}
      </div>
    </li>
  )
}
