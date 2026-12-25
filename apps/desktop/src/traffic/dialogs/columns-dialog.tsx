import * as React from "react"
import {
  ArrowDownIcon,
  ArrowUpIcon,
  PlusIcon,
  TrashIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Checkbox } from "@rawbyte/ui/components/checkbox"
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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { columnWidth } from "@rawbyte/ui/lib/table-columns"

import { t } from "@/messages"

import {
  type ChosenColumn,
  columnName,
  DEFAULT_COLUMNS,
  headerColumn,
  isHeaderName,
} from "../columns"
import type { Traffic } from "../traffic-context"

/** Shows, hides, orders, resizes and adds columns, all of it from the keyboard too. */
export function ColumnsDialog({
  traffic,
  onClose,
}: {
  traffic: Traffic
  onClose: () => void
}) {
  const { columns, setColumns } = traffic
  const change = (id: string, next: Partial<ChosenColumn>) =>
    setColumns((old) =>
      old.map((column) => (column.id === id ? { ...column, ...next } : column))
    )
  const swap = (index: number, step: number) =>
    setColumns((old) => {
      const next = [...old]
      const [moved] = next.splice(index, 1)
      if (moved) next.splice(index + step, 0, moved)
      return next
    })

  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{t("columns.title")}</DialogTitle>
          <DialogDescription>{t("columns.description")}</DialogDescription>
        </DialogHeader>
        <ul
          className="max-h-80 overflow-y-auto border"
          aria-label={t("columns.title")}
        >
          {columns.map((column, index) => {
            const name = columnName(column)
            return (
              <li
                key={column.id}
                className="flex h-9 items-center gap-1 border-b px-2 last:border-b-0"
              >
                <Label className="flex h-full min-w-0 flex-1 items-center gap-2">
                  <Checkbox
                    checked={column.isShown}
                    aria-label={t("columns.show", { name })}
                    onCheckedChange={(isShown) =>
                      change(column.id, {
                        isShown: isShown === true,
                        isWanted: isShown === true,
                      })
                    }
                  />
                  <span className="truncate">{name}</span>
                </Label>
                <WidthInput
                  name={name}
                  width={column.width}
                  onChange={(width) => change(column.id, { width })}
                />
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={t("columns.up", { name })}
                  disabled={index === 0}
                  onClick={() => swap(index, -1)}
                >
                  <ArrowUpIcon />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={t("columns.down", { name })}
                  disabled={index === columns.length - 1}
                  onClick={() => swap(index, 1)}
                >
                  <ArrowDownIcon />
                </Button>
                {column.header ? (
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t("columns.remove", { name })}
                    onClick={() =>
                      setColumns((old) =>
                        old.filter(({ id }) => id !== column.id)
                      )
                    }
                  >
                    <TrashIcon />
                  </Button>
                ) : (
                  <span className="size-6 shrink-0" />
                )}
              </li>
            )
          })}
        </ul>
        <AddColumn
          columns={columns}
          onAdd={(column) => setColumns((old) => [...old, column])}
        />
        <DialogFooter>
          <Button variant="outline" onClick={() => setColumns(DEFAULT_COLUMNS)}>
            {t("columns.reset")}
          </Button>
          <Button onClick={onClose}>{t("columns.done")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function WidthInput({
  name,
  width,
  onChange,
}: {
  name: string
  width: number
  onChange: (width: number) => void
}) {
  const [draft, setDraft] = React.useState<string | null>(null)
  return (
    <Input
      type="number"
      aria-label={t("columns.width", { name })}
      className="h-6 w-18 shrink-0"
      value={draft ?? String(width)}
      onChange={(event) => setDraft(event.target.value)}
      // A width such as 1 on the way to 120 must not resize the table.
      onBlur={() => {
        const next = Number(draft)
        if (draft !== null && next > 0) onChange(columnWidth(next))
        setDraft(null)
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur()
      }}
    />
  )
}

function AddColumn({
  columns,
  onAdd,
}: {
  columns: readonly ChosenColumn[]
  onAdd: (column: ChosenColumn) => void
}) {
  const id = React.useId()
  const [name, setName] = React.useState("")
  const [side, setSide] = React.useState<"request" | "response">("response")
  const [problem, setProblem] = React.useState<string | null>(null)

  const add = () => {
    const column = headerColumn({ side, name: name.trim() })
    if (!isHeaderName(name.trim())) setProblem(t("columns.invalidName"))
    else if (columns.some((known) => known.id === column.id)) {
      setProblem(t("columns.exists"))
    } else {
      onAdd(column)
      setName("")
      setProblem(null)
    }
  }

  return (
    <form
      className="flex flex-wrap items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        add()
      }}
    >
      <Label className="flex min-w-32 flex-1 flex-col items-start gap-1">
        {t("columns.headerName")}
        <Input
          value={name}
          spellCheck={false}
          autoComplete="off"
          aria-invalid={problem !== null || undefined}
          aria-describedby={`${id}-problem`}
          onChange={(event) => {
            setName(event.target.value)
            setProblem(null)
          }}
        />
      </Label>
      <div className="flex flex-col items-start gap-1">
        <Label htmlFor={`${id}-side`}>{t("columns.headerSide")}</Label>
        <Select
          value={side}
          onValueChange={(value) =>
            setSide(value === "request" ? "request" : "response")
          }
        >
          <SelectTrigger id={`${id}-side`}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="request">{t("columns.request")}</SelectItem>
            <SelectItem value="response">{t("columns.response")}</SelectItem>
          </SelectContent>
        </Select>
      </div>
      <Button type="submit" variant="outline">
        <PlusIcon />
        {t("columns.add")}
      </Button>
      <p
        id={`${id}-problem`}
        role="status"
        className="min-h-5 w-full text-destructive"
      >
        {problem}
      </p>
    </form>
  )
}
