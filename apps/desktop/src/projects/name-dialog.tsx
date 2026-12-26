import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { j } from "@/messages/projects"

import { problemOf } from "./store"

/** What a name is asked for. */
export type NamePurpose = "new" | "rename" | "duplicate"

/**
 * Asks for the name of a project. A refused name stays in the field, with the reason below it.
 *
 * @param props.closes The open project that is closed first.
 * @param props.onSubmit Rejects when nothing was changed.
 */
export function NameDialog({
  purpose,
  start = "",
  closes = null,
  onSubmit,
  onClose,
}: {
  purpose: NamePurpose
  start?: string
  closes?: string | null
  onSubmit: (name: string) => Promise<unknown>
  onClose: () => void
}) {
  const id = React.useId()
  const [name, setName] = React.useState(start)
  const [problem, setProblem] = React.useState<string | null>(null)
  const [isBusy, setIsBusy] = React.useState(false)
  const field = React.useRef<HTMLInputElement>(null)

  const submit = async () => {
    if (name.trim() === "") {
      setProblem(j("form.missing"))
      field.current?.focus()
      return
    }
    setIsBusy(true)
    setProblem(null)
    try {
      await onSubmit(name.trim())
      onClose()
    } catch (error) {
      const { reason, next } = problemOf(error)
      setProblem(j("form.failed", { reason, next: next ?? "" }).trim())
      setIsBusy(false)
      field.current?.focus()
    }
  }

  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && !isBusy && onClose()}>
      <DialogContent showCloseButton={false}>
        <form
          className="contents"
          onSubmit={(event) => {
            event.preventDefault()
            if (!isBusy) void submit()
          }}
        >
          <DialogHeader>
            <DialogTitle>{j(`${purpose}.title`)}</DialogTitle>
            <DialogDescription className="wrap-anywhere">
              {j(`${purpose}.text`)}
              {closes !== null && (
                <>
                  {" "}
                  <UntrustedText text={j("new.closes", { name: closes })} />
                </>
              )}
            </DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-2">
            <Label htmlFor={id}>{j("form.name")}</Label>
            <Input
              ref={field}
              id={id}
              value={name}
              autoComplete="off"
              spellCheck={false}
              aria-invalid={problem !== null || undefined}
              aria-describedby={problem === null ? undefined : `${id}-problem`}
              onFocus={(event) => event.target.select()}
              onChange={(event) => {
                setName(event.target.value)
                setProblem(null)
              }}
            />
            <p
              id={`${id}-problem`}
              role="alert"
              className="text-xs/5 wrap-anywhere text-destructive empty:hidden"
            >
              {problem}
            </p>
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              aria-disabled={isBusy || undefined}
              onClick={() => !isBusy && onClose()}
            >
              {j("form.cancel")}
            </Button>
            <Button type="submit" aria-disabled={isBusy || undefined}>
              {j(`${purpose}.button`)}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
