import type * as React from "react"
import { TrashIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Tag } from "@rawbyte/ui/components/tag"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { cn } from "cn"

import type { ActionId } from "@/actions/actions"
import { CommandButton } from "@/actions/command-button"
import { type MessageKey, t } from "@/messages"
import { ErrorState, LoadingState } from "@/states/screen-states"

import { formatMoment } from "../formats"
import { isMarkColor, MARK_FILLS } from "../marks"
import type { TrafficRow, TrafficSource } from "../source"
import { useLoaded } from "../use-loaded"
import { annotateAll, type ChangeHistory } from "../change-history"

/** Tags, color, comments and evidence of one exchange. */
export function NotesView({
  source,
  row,
  revision,
  history,
}: {
  source: TrafficSource
  row: TrafficRow
  /** Changes when the marks may be different. */
  revision: number
  history: ChangeHistory
}) {
  const { value, error, retry } = useLoaded(`${row.id} ${revision}`, (signal) =>
    source.get(row.id, signal)
  )
  if (error !== null) {
    return (
      <ErrorState
        title={t("inspector.failedTitle")}
        reason={error}
        code="traffic.get"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!value) return <LoadingState name={t("inspector.exchange")} />

  const { notes, evidence } = value
  const { tags, color } = value.row
  const removeNote = async (note: string) =>
    history.report(
      await annotateAll(source, [row.id], { remove_notes: [note] }),
      1
    )
  const unpin = async (id: `evi_${string}`) => {
    try {
      const { action } = await source.unpin({ evidence: id })
      history.report({ actions: [action], done: 1, problem: null }, 1)
    } catch (reason) {
      const problem = reason instanceof Error ? reason.message : String(reason)
      history.report({ actions: [], done: 0, problem }, 1)
    }
  }

  return (
    <div
      role="region"
      aria-label={t("inspector.notes")}
      tabIndex={0}
      className="flex size-full flex-col gap-4 overflow-auto p-3 text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
    >
      <Group title={t("notes.tags")} action="traffic.tag">
        {tags.length === 0 ? (
          <Nothing text="notes.noTags" />
        ) : (
          <ul className="flex flex-wrap gap-1">
            {tags.map((tag) => (
              <li key={tag} className="max-w-full">
                <Tag className="max-w-full overflow-hidden">
                  <UntrustedText text={tag} limit={200} />
                </Tag>
              </li>
            ))}
          </ul>
        )}
      </Group>
      <Group title={t("notes.color")} action="traffic.color">
        {isMarkColor(color) ? (
          <p className="flex items-center gap-2">
            <span
              aria-hidden="true"
              className={cn("size-3", MARK_FILLS[color])}
            />
            {t(`marks.${color}`)}
          </p>
        ) : (
          <Nothing text="marks.none" />
        )}
      </Group>
      <Group title={t("notes.comments")} action="traffic.comment">
        {notes.length === 0 ? (
          <Nothing text="notes.noComments" />
        ) : (
          <ul className="border">
            {notes.map((note, index) => (
              <Entry
                key={index}
                label={t("notes.removeComment")}
                onRemove={() => void removeNote(note)}
              >
                <UntrustedText text={note} limit={10_000} />
              </Entry>
            ))}
          </ul>
        )}
      </Group>
      <Group title={t("notes.evidence")} action="message.saveEvidence">
        {evidence.length === 0 ? (
          <Nothing text="notes.noEvidence" />
        ) : (
          <ul className="border">
            {evidence.map(({ id, note, created }) => (
              <Entry
                key={id}
                label={t("notes.unpin")}
                onRemove={() => void unpin(id)}
              >
                <span className="block text-2xs text-muted-foreground">
                  {formatMoment(created)}
                </span>
                <UntrustedText text={note} limit={10_000} />
              </Entry>
            ))}
          </ul>
        )}
      </Group>
    </div>
  )
}

function Nothing({ text }: { text: MessageKey }) {
  return <p className="text-muted-foreground">{t(text)}</p>
}

function Group({
  title,
  action,
  children,
}: {
  title: string
  action: ActionId
  children: React.ReactNode
}) {
  return (
    <section className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2 border-b pb-1">
        <h3 className="text-2xs font-medium text-muted-foreground">{title}</h3>
        <CommandButton action={action} variant="outline" />
      </div>
      {children}
    </section>
  )
}

function Entry({
  label,
  onRemove,
  children,
}: {
  label: string
  onRemove: () => void
  children: React.ReactNode
}) {
  return (
    <li className="flex items-start gap-2 border-b p-2 last:border-b-0">
      <div className="min-w-0 flex-1 wrap-anywhere">{children}</div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={label}
        onClick={onRemove}
      >
        <TrashIcon />
      </Button>
    </li>
  )
}
