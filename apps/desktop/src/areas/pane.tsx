import type * as React from "react"
import { cn } from "cn"

import { CommandButton } from "@/actions/command-button"
import { t } from "@/messages"
import { EmptyState } from "@/states/screen-states"

import type { Column, PaneSpec } from "./layouts"

/** The pane width from which a column is shown. */
const VISIBLE_FROM: Readonly<Record<Column["priority"], string>> = {
  1: "",
  2: "hidden @min-[560px]/pane:table-cell",
  3: "hidden @min-[720px]/pane:table-cell",
  4: "hidden @min-[960px]/pane:table-cell",
}

/**
 * One pane with its title, its table header if it has one, and its content.
 *
 * @param props.children Replaces the empty state.
 */
export function PaneView({
  spec,
  children,
}: {
  spec: PaneSpec
  children?: React.ReactNode
}) {
  const title = t(`pane.${spec.id}`)
  return (
    <section
      aria-label={title}
      data-pane={spec.id}
      className="@container/pane flex size-full min-h-0 min-w-0 flex-col"
    >
      <h2 className="flex h-7 shrink-0 items-center border-b px-(--pane-padding) text-2xs font-medium text-muted-foreground">
        <span className="truncate">{title}</span>
      </h2>
      {spec.columns && <TableHeader columns={spec.columns} label={title} />}
      <div className="min-h-0 flex-1">
        {children ?? (
          <EmptyState
            title={spec.action ? t("state.empty") : title}
            description={t(`empty.${spec.id}`)}
            action={
              spec.action && (
                <CommandButton action={spec.action} variant="outline" />
              )
            }
          />
        )}
      </div>
    </section>
  )
}

function TableHeader({
  columns,
  label,
}: {
  columns: readonly Column[]
  label: string
}) {
  return (
    <table aria-label={label} className="w-full shrink-0 table-fixed border-b">
      <thead>
        <tr>
          {columns.map(({ id, width, isNumber, priority }) => (
            <th
              key={id}
              scope="col"
              style={width === undefined ? undefined : { width: width * 4 }}
              className={cn(
                "h-(--row-height) truncate px-2 text-2xs font-medium text-muted-foreground",
                isNumber ? "text-right" : "text-left",
                VISIBLE_FROM[priority]
              )}
            >
              {t(`column.${id}`)}
            </th>
          ))}
        </tr>
      </thead>
    </table>
  )
}
