import * as React from "react"
import { DotsThreeIcon } from "@phosphor-icons/react"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@rawbyte/ui/components/alert-dialog"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { Input } from "@rawbyte/ui/components/input"

import { a } from "@/messages/agent"

import { useAgent } from "./agent-context"
import { reasonOf } from "./chat-context"
import type { ConversationId } from "./source"

/** Longest name of a conversation. */
const MAX_NAME = 200

/** Renames or deletes one conversation. */
export function ConversationMenu({
  id,
  title,
  messages,
}: {
  id: ConversationId
  title: string
  messages: number
}) {
  const [dialog, setDialog] = React.useState<"rename" | "delete" | null>(null)
  const close = () => setDialog(null)
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label={a("chat.menu")}>
            <DotsThreeIcon weight="bold" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-40">
          <DropdownMenuItem onSelect={() => setDialog("rename")}>
            {a("chat.rename")}
          </DropdownMenuItem>
          <DropdownMenuItem
            variant="destructive"
            onSelect={() => setDialog("delete")}
          >
            {a("chat.delete")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {dialog === "rename" && (
        <RenameDialog id={id} title={title} onClose={close} />
      )}
      {dialog === "delete" && (
        <DeleteDialog id={id} messages={messages} onClose={close} />
      )}
    </>
  )
}

/** Runs one call at a time, closes after success and keeps the reason of a failure. */
function useCall(onDone: () => void) {
  const [isBusy, setIsBusy] = React.useState(false)
  const [problem, setProblem] = React.useState<string | null>(null)
  const start = (call: Promise<void>) => {
    setIsBusy(true)
    setProblem(null)
    call.then(onDone, (error: unknown) => {
      setIsBusy(false)
      setProblem(a("chat.failed", { reason: reasonOf(error) }))
    })
  }
  return { isBusy, problem, start }
}

function RenameDialog({
  id,
  title,
  onClose,
}: {
  id: ConversationId
  title: string
  onClose: () => void
}) {
  const source = useAgent()?.source
  const fieldId = React.useId()
  const [name, setName] = React.useState(title)
  const { isBusy, problem, start } = useCall(onClose)
  const isEmpty = name.trim() === ""
  return (
    <Dialog
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose()
      }}
    >
      <DialogContent aria-describedby={undefined}>
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault()
            if (source && !isEmpty && !isBusy) {
              start(source.rename(id, name.trim()))
            }
          }}
        >
          <DialogHeader>
            <DialogTitle>{a("chat.renameTitle")}</DialogTitle>
          </DialogHeader>
          <div className="flex flex-col gap-1">
            <label htmlFor={fieldId} className="text-xs/5">
              {a("chat.name")}
            </label>
            <Input
              id={fieldId}
              value={name}
              maxLength={MAX_NAME}
              onChange={(event) => setName(event.target.value)}
            />
            <Problem text={problem} />
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              {a("chat.cancel")}
            </Button>
            <Button type="submit" disabled={isEmpty || isBusy}>
              {a("chat.save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function DeleteDialog({
  id,
  messages,
  onClose,
}: {
  id: ConversationId
  messages: number
  onClose: () => void
}) {
  const agent = useAgent()
  const { isBusy, problem, start } = useCall(() => {
    onClose()
    if (agent?.openId === id) agent.open(null)
    agent?.drafts.set(id, undefined)
    agent?.planDrafts.set(id, undefined)
  })
  return (
    <AlertDialog
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose()
      }}
    >
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{a("chat.deleteTitle")}</AlertDialogTitle>
          <AlertDialogDescription>
            {a("chat.deleteText", { count: messages })}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <Problem text={problem} />
        <AlertDialogFooter>
          <AlertDialogCancel>{a("chat.cancel")}</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            disabled={isBusy}
            onClick={(event) => {
              // The dialog stays open until the engine has answered.
              event.preventDefault()
              if (agent) start(agent.source.remove(id))
            }}
          >
            {a("chat.delete")}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}

function Problem({ text }: { text: string | null }) {
  return (
    <p role="alert" className="text-xs/5 text-destructive empty:hidden">
      {text}
    </p>
  )
}
