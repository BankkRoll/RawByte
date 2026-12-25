import * as React from "react"
import {
  ArrowUpIcon,
  EyeIcon,
  StopIcon,
  WarningCircleIcon,
  XIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import {
  AttachmentChip,
  Attachments,
} from "@rawbyte/ui/components/ai/attachments"
import { PromptInput } from "@rawbyte/ui/components/ai/prompt-input"
import { Queue } from "@rawbyte/ui/components/ai/queue"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Button } from "@rawbyte/ui/components/button"

import { a } from "@/messages/agent"

import { AttachMenu } from "./attach-menu"
import { attachmentKey, openable } from "./attachment-key"
import { useChat } from "./chat-context"
import { ContextControl } from "./context-control"
import { DiskFileNote } from "./disk-file-note"
import { ModelControl } from "./model-control"
import { lengthText, obstacleText } from "./obstacle"
import type { OpenSettings } from "./open-settings"
import { OutgoingDialog } from "./outgoing-dialog"
import { PermissionControl } from "./permission-control"
import type {
  Attachment,
  ConversationId,
  ConversationState,
  MessageDraft,
  Obstacle,
} from "./source"

/**
 * Where a person writes, with everything that decides what happens to the message: what it takes
 * along, what the agent may do, which model answers and how much room is left.
 */
export function Composer({
  id,
  state,
  draft,
  onDraftChange,
  problem,
  onProblemChange,
  onSent,
  isPreviewing,
  onPreviewChange,
  onSettings,
  inputRef,
}: {
  id: ConversationId
  state: ConversationState
  draft: MessageDraft
  onDraftChange: (draft: MessageDraft) => void
  /** Why the last call failed. */
  problem: string | null
  onProblemChange: (problem: string | null) => void
  /** Hears which message the engine has accepted. */
  onSent: (draft: MessageDraft) => void
  isPreviewing: boolean
  onPreviewChange: (isPreviewing: boolean) => void
  onSettings: OpenSettings
  inputRef: React.RefObject<HTMLTextAreaElement | null>
}) {
  const { source, attempt, openEvidence } = useChat()
  const [isSending, setIsSending] = React.useState(false)
  const { run, obstacle, queue } = state
  const isWorking = run.kind !== "idle"
  const isEmpty = draft.text.trim() === ""
  const tooLong = lengthText(draft)
  const diskFiles = draft.attachments.filter(({ kind }) => kind === "disk_file")
  const reason =
    obstacle !== null
      ? obstacleText(obstacle).what
      : isEmpty
        ? a("composer.empty")
        : tooLong || undefined

  const send = () => {
    if (reason !== undefined || isSending) return
    setIsSending(true)
    onPreviewChange(false)
    attempt(
      source
        .send(id, { ...draft, text: draft.text.trim() })
        .then(() => {
          onSent(draft)
          onProblemChange(null)
        })
        .finally(() => setIsSending(false))
    )
  }
  const toggle = (attachment: Attachment) => {
    const key = attachmentKey(attachment)
    const others = draft.attachments.filter((old) => attachmentKey(old) !== key)
    onDraftChange({
      ...draft,
      attachments:
        others.length === draft.attachments.length
          ? [...others, attachment]
          : others,
    })
  }
  const add = (added: readonly Attachment[]) => {
    const keys = new Set(added.map(attachmentKey))
    onDraftChange({
      ...draft,
      attachments: [
        ...draft.attachments.filter((old) => !keys.has(attachmentKey(old))),
        ...added,
      ],
    })
  }
  const setQueue = (entries: string[]) => attempt(source.setQueue(id, entries))
  const queued = queue.map((entry) => entry.id)

  return (
    <div className="shrink-0 border-t bg-sidebar">
      {queue.length > 0 && (
        <Queue
          title={a("composer.queueTitle", { count: queue.length })}
          entries={queue.map((entry) => ({
            id: entry.id,
            text: <Prose text={entry.text} />,
          }))}
          labels={{
            moveUp: a("composer.moveUp"),
            remove: a("composer.removeQueued"),
          }}
          onMoveUp={(entry) => {
            const place = queued.indexOf(entry)
            setQueue(queued.toSpliced(place, 1).toSpliced(place - 1, 0, entry))
          }}
          onRemove={(entry) =>
            setQueue(queued.filter((other) => other !== entry))
          }
        />
      )}
      <div className="flex w-full max-w-230 min-w-0 flex-col gap-2 p-2">
        {obstacle && (
          <ObstacleNotice
            obstacle={obstacle}
            onSettings={() => onSettings("ai")}
          />
        )}
        {problem !== null && (
          <div
            role="alert"
            className="flex min-w-0 items-start gap-2 border border-destructive bg-background px-2 py-1 text-xs/5"
          >
            <span className="min-w-0 flex-1 wrap-anywhere">
              {a("chat.failed", { reason: problem })}
            </span>
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label={a("chat.dismiss")}
              onClick={() => onProblemChange(null)}
            >
              <XIcon />
            </Button>
          </div>
        )}
        {tooLong !== "" && (
          <p className="text-xs/5 text-destructive">{tooLong}</p>
        )}
        <PromptInput
          inputRef={inputRef}
          label={a("composer.label")}
          placeholder={a(
            isWorking ? "composer.placeholderRunning" : "composer.placeholder"
          )}
          value={draft.text}
          onChange={(text) => onDraftChange({ ...draft, text })}
          onSend={send}
          isDisabled={isSending}
          {...(draft.attachments.length > 0 && {
            attachments: (
              <div className="flex min-w-0 flex-col gap-1">
                <Attachments label={a("composer.attached")}>
                  {draft.attachments.map((attachment) => (
                    <AttachmentChip
                      key={attachmentKey(attachment)}
                      kind={attachment.kind}
                      removeLabel={a("composer.removeAttachment")}
                      {...openable(attachment, openEvidence)}
                      onRemove={() => toggle(attachment)}
                    >
                      <Prose text={attachment.label.untrusted_content} />
                    </AttachmentChip>
                  ))}
                </Attachments>
                {diskFiles.length > 0 && (
                  <DiskFileNote count={diskFiles.length} model={state.model} />
                )}
              </div>
            ),
          })}
          controls={
            <>
              <AttachMenu
                attached={draft.attachments}
                model={state.model}
                onToggle={toggle}
                onAdd={add}
              />
              <PermissionControl
                id={id}
                permissions={state.permissions}
                onManage={() => onSettings("permissions")}
              />
              <ModelControl
                id={id}
                choice={state.model}
                onManage={() => onSettings("ai")}
              />
              <span className="ml-auto flex shrink-0 items-center gap-1">
                {state.usage && <ContextControl id={id} usage={state.usage} />}
                <ActionButton
                  label={a("composer.preview")}
                  variant="ghost"
                  size="icon-sm"
                  tooltipSide="top"
                  unavailable={
                    isEmpty && draft.attachments.length === 0
                      ? a("composer.empty")
                      : undefined
                  }
                  onClick={() => onPreviewChange(true)}
                >
                  <EyeIcon />
                </ActionButton>
                {isWorking && (
                  <ActionButton
                    label={a("composer.stop")}
                    variant="outline"
                    size="icon-sm"
                    tooltipSide="top"
                    unavailable={
                      run.kind === "stopping"
                        ? a("composer.stopping")
                        : undefined
                    }
                    onClick={() => attempt(source.stop(id))}
                  >
                    <StopIcon weight="fill" />
                  </ActionButton>
                )}
                <ActionButton
                  label={a(isWorking ? "composer.queue" : "composer.send")}
                  size="icon-sm"
                  tooltipSide="top"
                  unavailable={reason}
                  onClick={send}
                >
                  <ArrowUpIcon />
                </ActionButton>
              </span>
            </>
          }
        />
      </div>
      {isPreviewing && (
        <OutgoingDialog
          id={id}
          draft={draft}
          reason={reason}
          onSend={send}
          onClose={() => onPreviewChange(false)}
          onFocusReturn={() => inputRef.current?.focus()}
        />
      )}
    </div>
  )
}

function ObstacleNotice({
  obstacle,
  onSettings,
}: {
  obstacle: Obstacle
  onSettings: () => void
}) {
  const { what, next } = obstacleText(obstacle)
  return (
    <div
      data-slot="obstacle"
      className="flex min-w-0 flex-wrap items-center gap-2 border bg-background px-2 py-1 text-xs/5"
    >
      <WarningCircleIcon
        aria-hidden="true"
        className="size-3.5 shrink-0 text-warning"
      />
      <p className="min-w-40 flex-1 wrap-anywhere">
        <span className="font-medium">{what}</span> {next}
      </p>
      {obstacle.kind === "no_model" && (
        <Button size="sm" onClick={onSettings}>
          {a("noModel.connect")}
        </Button>
      )}
      {obstacle.kind === "limit_reached" && (
        <Button variant="outline" size="sm" onClick={onSettings}>
          {a("obstacle.settings")}
        </Button>
      )}
    </div>
  )
}
