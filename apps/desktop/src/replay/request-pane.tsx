import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { r } from "@/messages/replay"
import { ErrorState, LoadingState } from "@/states/screen-states"
import { useLoaded } from "@/traffic/use-loaded"

import { GateLine, NameDifference } from "./destination"
import { FieldEditor } from "./field-editor"
import { FixesBar } from "./fixes-bar"
import { OutgoingFrames } from "./outgoing-frames"
import { RawEditor } from "./raw-editor"
import { useTabState } from "./replay-context"
import { RequestBar } from "./request-bar"
import { SendProgress, SendQuestion, SendRefusal } from "./send-state"
import { SentPreview } from "./sent-preview"
import type { ReplaySource } from "./source"
import type { SaveState, TabWork } from "./tab-work"
import { VariableMenu } from "./variable-menu"

const VIEWS = ["fields", "raw", "preview", "frames"] as const

/** One way to look at a request. */
export type RequestView = (typeof VIEWS)[number]

/** Puts text into a field as if it had been typed, so that the field reports it. */
function insertInto(
  field: HTMLInputElement | HTMLTextAreaElement,
  text: string
): void {
  field.focus()
  const { selectionStart, selectionEnd, value } = field
  field.setRangeText(
    text,
    selectionStart ?? value.length,
    selectionEnd ?? value.length,
    "end"
  )
  field.dispatchEvent(new Event("input", { bubbles: true }))
}

/** The request that is worked on, or a version of it, with everything that decides what is sent. */
export function RequestPane({
  source,
  work,
  view,
  onViewChange,
  onRestore,
}: {
  source: ReplaySource
  work: TabWork
  view: RequestView
  onViewChange: (view: RequestView) => void
  onRestore: () => void
}) {
  const state = useTabState(work)
  const { status, error, shown, check, run, refusal, save, versions } = state
  const identities = useLoaded("identities", (signal) =>
    source.identities(signal)
  )
  const panelId = React.useId()
  const field = React.useRef<HTMLInputElement | HTMLTextAreaElement | null>(
    null
  )
  const draft = work.current()
  const isReadOnly = shown !== null

  if (status === "failed") {
    return (
      <ErrorState
        title={r("request.failed")}
        reason={inert(error ?? "")}
        code="replay.draft.get"
        isDataSafe
        onRetry={() => void work.load()}
      />
    )
  }
  if (shown && shown.error !== null) {
    return (
      <ErrorState
        title={r("request.failed")}
        reason={inert(shown.error)}
        code="replay.version.get"
        isDataSafe
        onRetry={() => work.show(shown.id)}
      />
    )
  }
  if (!draft) return <LoadingState name={r("request.loading")} />

  const { conversation } = draft
  const views = VIEWS.filter((known) => known !== "frames" || conversation)
  const active = views.includes(view) ? view : "fields"
  const name = shown?.id ?? work.id
  const canInsert = !isReadOnly && active !== "preview"

  return (
    <div className="flex size-full min-h-0 flex-col overflow-y-auto">
      {shown && (
        <div
          role="note"
          className="flex shrink-0 flex-wrap items-center gap-2 border-b bg-card px-2 py-1 text-2xs/4"
        >
          <span className="min-w-40 flex-1">
            {r("request.versionShown", {
              number: versions.find(({ id }) => id === shown.id)?.number ?? "",
            })}
          </span>
          <Button variant="outline" size="xs" onClick={onRestore}>
            {r("versions.restore")}
          </Button>
          <Button variant="outline" size="xs" onClick={() => work.show(null)}>
            {r("request.toDraft")}
          </Button>
        </div>
      )}
      {run?.approval ? (
        <SendQuestion approval={run.approval} source={source.approvals} />
      ) : (
        run && <SendProgress {...run} onCancel={() => work.cancel()} />
      )}
      {refusal && <SendRefusal refusal={refusal} />}
      <SaveProblem save={save} work={work} />
      {/* In a low pane the settings scroll, so that the request always keeps room. */}
      <div className="max-h-1/2 shrink-0 overflow-y-auto">
        <RequestBar
          key={name}
          draft={draft}
          limits={source.limits}
          identities={identities.value ?? []}
          isReadOnly={isReadOnly}
          onChange={(change, edit) => work.change(change, edit)}
        />
        <NameDifference draft={draft} />
        <GateLine check={check} onAgain={() => work.recheck()} />
      </div>
      <div className="flex h-8 shrink-0 items-center gap-1 border-b pr-1">
        <Tabs
          value={active}
          onValueChange={(value) => {
            const next = VIEWS.find((known) => known === value)
            if (next) onViewChange(next)
          }}
          className="no-scrollbar h-full min-w-0 flex-1 overflow-x-auto overflow-y-hidden"
        >
          <TabsList
            variant="line"
            aria-label={r("request.views")}
            className="h-full! px-1"
          >
            {views.map((known) => (
              <TabsTrigger key={known} value={known} aria-controls={panelId}>
                {r(`request.${known}`)}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <SaveLine save={save} />
        {canInsert && (
          <VariableMenu
            source={source}
            unavailable={draft.is_raw ? r("variables.rawOff") : undefined}
            onInsert={(text) => {
              if (field.current?.isConnected) insertInto(field.current, text)
            }}
          />
        )}
      </div>
      <div
        id={panelId}
        role="tabpanel"
        aria-label={r(`request.${active}`)}
        className="min-h-32 flex-1"
        onFocus={({ target }) => {
          if (
            target instanceof HTMLInputElement ||
            target instanceof HTMLTextAreaElement
          ) {
            field.current = target
          }
        }}
      >
        {active === "fields" ? (
          <FieldEditor
            key={name}
            draft={draft}
            isReadOnly={isReadOnly}
            onChange={(message, edit) => work.change({ message }, edit)}
            onRaw={() => onViewChange("raw")}
          />
        ) : active === "raw" ? (
          <RawEditor
            draft={draft}
            name={name}
            revision={state.messageRevision}
            isReadOnly={isReadOnly}
            onChange={(message, isPasted) =>
              work.change({ message }, isPasted ? null : "message", true)
            }
            onUndo={() => work.undo()}
            onRedo={() => work.redo()}
          />
        ) : active === "preview" ? (
          <SentPreview check={check} />
        ) : (
          conversation && (
            <OutgoingFrames
              conversation={conversation}
              isReadOnly={isReadOnly}
              isAvailable={source.limits.conversations.includes(
                conversation.kind
              )}
              onChange={(next, edit) =>
                work.change({ conversation: next }, edit)
              }
            />
          )
        )}
      </div>
      <FixesBar
        draft={draft}
        applied={check.value?.fixes ?? null}
        isReadOnly={isReadOnly}
        onChange={(change) => work.change(change)}
      />
    </div>
  )
}

function SaveLine({ save }: { save: SaveState }) {
  if (save.status === "failed") return null
  return (
    <span
      role="status"
      data-testid="save-state"
      data-state={save.status}
      className="hidden shrink-0 text-2xs text-muted-foreground @min-[440px]/pane:inline"
    >
      {r(save.status === "saved" ? "save.saved" : "save.waiting")}
    </span>
  )
}

function SaveProblem({ save, work }: { save: SaveState; work: TabWork }) {
  if (save.status !== "failed") return null
  return (
    <div
      role="alert"
      className="flex shrink-0 flex-wrap items-center gap-2 border-b bg-card px-2 py-1 text-2xs/4"
    >
      <span className="min-w-40 flex-1 wrap-anywhere text-destructive">
        {save.isConflict
          ? r("save.conflict")
          : r("save.failed", { reason: inert(save.reason) })}
      </span>
      {save.isConflict ? (
        <>
          <Button
            variant="outline"
            size="xs"
            onClick={() => void work.settle("this")}
          >
            {r("save.keepThis")}
          </Button>
          <Button
            variant="outline"
            size="xs"
            onClick={() => void work.settle("other")}
          >
            {r("save.takeOther")}
          </Button>
        </>
      ) : (
        <Button variant="outline" size="xs" onClick={() => work.retrySave()}>
          {r("save.retry")}
        </Button>
      )}
    </div>
  )
}
