import * as React from "react"
import type { TrafficAnnotateInput } from "@rawbyte/protocol"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import {
  Field,
  FieldDescription,
  FieldLabel,
} from "@rawbyte/ui/components/field"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"
import { Textarea } from "@rawbyte/ui/components/textarea"
import { cn } from "cn"

import { t } from "@/messages"

import { formatCount } from "../formats"
import { MARK_COLORS, MARK_FILLS } from "../marks"
import type { TrafficRow } from "../source"
import type { Traffic } from "../traffic-context"
import { annotateAll, type ChangeHistory, pinAll } from "../change-history"

/** The marks that a dialog can change. */
export type MarkKind = "tags" | "color" | "comment" | "pin"

const TITLES = {
  tags: ["marks.tagsTitle", "marks.tagsTitleOne"],
  color: ["marks.colorTitle", "marks.colorTitleOne"],
  comment: ["marks.commentTitle", "marks.commentTitleOne"],
  pin: ["marks.pinTitle", "marks.pinTitleOne"],
} as const

const COLORS = [...MARK_COLORS, "none"] as const

/** Splits a list that was typed with commas. */
export function namesIn(text: string): string[] {
  const names = text.split(",").map((name) => name.trim())
  return [...new Set(names)].filter((name) => name !== "")
}

/** Changes tags, color or comments of the selection, or saves it as evidence. The title has the count. */
export function MarksDialog({
  kind,
  rows,
  traffic,
  history,
  onClose,
}: {
  kind: MarkKind
  rows: readonly TrafficRow[]
  traffic: Traffic
  history: ChangeHistory
  onClose: () => void
}) {
  const id = React.useId()
  const [first, setFirst] = React.useState("")
  const [second, setSecond] = React.useState("")
  const [color, setColor] = React.useState<(typeof COLORS)[number]>("red")
  const [isBusy, setIsBusy] = React.useState(false)
  const [many, one] = TITLES[kind]
  const count = rows.length

  const change: Omit<TrafficAnnotateInput, "exchanges"> =
    kind === "tags"
      ? { add_tags: namesIn(first), remove_tags: namesIn(second) }
      : kind === "color"
        ? { color }
        : { add_notes: [first.trim()] }
  const isReady =
    kind === "color" ||
    kind === "pin" ||
    first.trim() !== "" ||
    (kind === "tags" && namesIn(second).length > 0)

  const apply = async () => {
    setIsBusy(true)
    const ids = rows.map((row) => row.id)
    const outcome =
      kind === "pin"
        ? await pinAll(traffic.source, ids, first.trim())
        : await annotateAll(traffic.source, ids, change)
    history.report(outcome, count)
    onClose()
  }

  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && !isBusy && onClose()}>
      <DialogContent>
        <form
          className="contents"
          onSubmit={(event) => {
            event.preventDefault()
            if (isReady && !isBusy) void apply()
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {count === 1 ? t(one) : t(many, { count: formatCount(count) })}
            </DialogTitle>
            <DialogDescription>{t("marks.description")}</DialogDescription>
          </DialogHeader>
          {kind === "tags" && (
            <>
              <Field>
                <FieldLabel htmlFor={`${id}-add`}>{t("marks.add")}</FieldLabel>
                <Input
                  id={`${id}-add`}
                  value={first}
                  aria-describedby={`${id}-hint`}
                  onChange={(event) => setFirst(event.target.value)}
                />
                <FieldDescription id={`${id}-hint`}>
                  {t("marks.addHint")}
                </FieldDescription>
              </Field>
              <Field>
                <FieldLabel htmlFor={`${id}-remove`}>
                  {t("marks.remove")}
                </FieldLabel>
                <Input
                  id={`${id}-remove`}
                  value={second}
                  onChange={(event) => setSecond(event.target.value)}
                />
              </Field>
            </>
          )}
          {kind === "color" && (
            <RadioGroup
              aria-label={t("marks.color")}
              value={color}
              onValueChange={(value) => {
                const next = COLORS.find((known) => known === value)
                if (next) setColor(next)
              }}
              // Inside a form the group adds hidden native inputs, which the browser makes round.
              className="grid grid-cols-2 [&_input]:appearance-none [&_input]:rounded-none"
            >
              {COLORS.map((name) => (
                <Label key={name} className="flex h-7 items-center gap-2">
                  <RadioGroupItem value={name} />
                  <span
                    aria-hidden="true"
                    className={cn(
                      "size-3 border",
                      name !== "none" && MARK_FILLS[name]
                    )}
                  />
                  {t(`marks.${name}`)}
                </Label>
              ))}
            </RadioGroup>
          )}
          {(kind === "comment" || kind === "pin") && (
            <Field>
              <FieldLabel htmlFor={`${id}-text`}>
                {t(kind === "pin" ? "marks.pinNote" : "marks.comment")}
              </FieldLabel>
              <Textarea
                id={`${id}-text`}
                value={first}
                rows={4}
                onChange={(event) => setFirst(event.target.value)}
              />
            </Field>
          )}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={isBusy}
              onClick={onClose}
            >
              {t("marks.cancel")}
            </Button>
            <Button type="submit" disabled={!isReady || isBusy}>
              {t("marks.apply")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
