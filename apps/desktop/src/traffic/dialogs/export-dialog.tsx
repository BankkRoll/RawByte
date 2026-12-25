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
import { Label } from "@rawbyte/ui/components/label"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"

import { t } from "@/messages"

import { copyText } from "../clipboard"
import { jsonOf, spreadsheetOf } from "../copy/table"
import { formatCount } from "../formats"
import type { TrafficRow } from "../source"

const FORMATS = { spreadsheet: spreadsheetOf, json: jsonOf } as const
const NAMES = ["spreadsheet", "json"] as const

/** Copies the selected rows for another program. */
export function ExportDialog({
  rows,
  onClose,
}: {
  rows: readonly TrafficRow[]
  onClose: () => void
}) {
  const [format, setFormat] =
    React.useState<keyof typeof FORMATS>("spreadsheet")
  const count = rows.length
  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {count === 1
              ? t("export.titleOne")
              : t("export.title", { count: formatCount(count) })}
          </DialogTitle>
          <DialogDescription>{t("export.description")}</DialogDescription>
        </DialogHeader>
        <RadioGroup
          aria-label={t("export.format")}
          value={format}
          onValueChange={(value) =>
            setFormat(value === "json" ? "json" : "spreadsheet")
          }
        >
          {NAMES.map((name) => (
            <Label key={name} className="flex h-7 items-center gap-2">
              <RadioGroupItem value={name} />
              {t(`export.${name}`)}
            </Label>
          ))}
        </RadioGroup>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("marks.cancel")}
          </Button>
          <Button
            onClick={() => {
              void copyText(FORMATS[format](rows))
              onClose()
            }}
          >
            {t("export.copy")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
