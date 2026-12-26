import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { c } from "@/messages/capture"
import { EDITED_BYTES } from "@/replay/field-editor"
import { type EditorWords, RawEditor } from "@/replay/raw-editor"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { formatCount, formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"
import { useLoaded } from "@/traffic/use-loaded"

import { decide, reportFailure } from "./capture-context"
import { wrongLength } from "./length"
import type { ItemOutput, RunId } from "./source"
import { type CaptureStore, type CaptureView, isChanged } from "./store"

const WORDS: EditorWords = {
  text: c("item.text"),
  hex: c("item.hex"),
  large: c("item.large", { size: formatSize(EDITED_BYTES) }),
}

/** Writes where an item goes, or where it came from. */
export function addressOf({ traffic }: ItemOutput): string {
  const { scheme, host, port, path } = traffic.untrusted_content
  const isUsual = port === (scheme === "https" ? 443 : 80)
  return `${scheme}://${host}${isUsual ? "" : `:${port}`}${path ?? ""}`
}

/** The content of the item that the person looks at, ready to be changed. */
export function ItemPane({
  store,
  view,
}: {
  store: CaptureStore
  view: CaptureView
}) {
  const item = view.items.find((known) => known.item === view.active)
  if (view.hasLost) {
    return (
      <EmptyState title={c("item.lostTitle")} description={c("item.lost")} />
    )
  }
  if (!item || !view.proxy) return null
  return (
    <Item
      key={`${view.proxy.run} ${item.item}`}
      store={store}
      view={view}
      run={view.proxy.run}
      item={item}
    />
  )
}

function Item({
  store,
  view,
  run,
  item,
}: {
  store: CaptureStore
  view: CaptureView
  run: RunId
  item: ItemOutput
}) {
  const [showsOriginal, setShowsOriginal] = React.useState(false)
  const number = item.item
  const isOutside = item.kind === "outside"
  const { value, error, retry } = useLoaded(
    isOutside ? null : `${run} ${number}`,
    async () => {
      const content = await store.source.item(run, number)
      store.open(number, content.bytes, content.isHttp2)
      return content
    }
  )
  const draft = view.drafts.get(number)
  const bytes = draft?.bytes
  const length = bytes ? wrongLength(bytes) : null
  const { host } = item.traffic.untrusted_content
  const isAnswer = draft?.purpose === "answer"
  const hasChanged = draft !== undefined && isChanged(draft)
  const skipped = view.proxy?.skip_hosts ?? []

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b px-2 py-1 text-2xs">
        <span className="shrink-0 text-muted-foreground">
          {c(`kind.${item.kind}`)}
        </span>
        <h3 className="min-w-24 flex-1 truncate text-xs">
          <UntrustedText text={addressOf(item)} hasTitle />
        </h3>
        {draft && (
          <span
            role="status"
            className={
              hasChanged
                ? "border border-warning px-1 text-warning"
                : "text-muted-foreground"
            }
          >
            {c(
              isAnswer
                ? "item.answering"
                : hasChanged
                  ? "item.changed"
                  : "item.unchanged"
            )}
          </span>
        )}
        {hasChanged && (
          <Button
            variant="outline"
            size="sm"
            aria-pressed={showsOriginal}
            onClick={() => setShowsOriginal((shows) => !shows)}
          >
            {c("item.original")}
          </Button>
        )}
        {hasChanged && !isAnswer && (
          <Button
            variant="outline"
            size="sm"
            onClick={() => store.write(number, draft.original, false)}
          >
            {c("item.reset")}
          </Button>
        )}
        <Button
          variant="outline"
          size="sm"
          onClick={() =>
            void store
              .skipHosts([...skipped, host])
              .catch((failure: unknown) =>
                reportFailure("failed.hold", failure)
              )
          }
        >
          {c("item.skipHost")}
        </Button>
      </div>
      {isOutside ? (
        <Notice>{c("item.outside")}</Notice>
      ) : error !== null ? (
        <ErrorState
          title={c("item.failed")}
          reason={error}
          code="intercept.get"
          isDataSafe
          onRetry={retry}
        />
      ) : !value || !draft ? (
        <LoadingState name={c("item.name")} />
      ) : (
        <>
          {isAnswer && <Notice>{c("item.answerText")}</Notice>}
          {!value.isEditable && !isAnswer && (
            <Notice>{c("item.partly")}</Notice>
          )}
          {draft.isHttp2 && <Notice>{c("item.http2")}</Notice>}
          <div className="min-h-0 flex-1">
            {showsOriginal && hasChanged ? (
              <RawEditor
                draft={{ message: draft.original, protocol: "http1" }}
                name={`${run} ${number} original`}
                revision={0}
                isReadOnly
                words={WORDS}
                onChange={() => undefined}
                onUndo={() => undefined}
                onRedo={() => undefined}
              />
            ) : (
              <RawEditor
                draft={{ message: draft.bytes, protocol: "http1" }}
                name={`${run} ${number} ${draft.purpose}`}
                revision={draft.revision}
                isReadOnly={!value.isEditable && !isAnswer}
                words={WORDS}
                onChange={(next) => store.write(number, next, true)}
                onUndo={() => store.step(number, "undo")}
                onRedo={() => store.step(number, "redo")}
              />
            )}
          </div>
          {length && hasChanged && !item.kind.startsWith("message") && (
            <div className="flex shrink-0 flex-wrap items-center gap-2 border-t bg-card px-2 py-1 text-2xs/4">
              <p role="status" className="min-w-0 flex-1 text-warning">
                {c("item.length", {
                  declared: length.declared,
                  actual: formatCount(length.actual),
                })}
              </p>
              <Button
                variant="outline"
                size="sm"
                onClick={() => store.write(number, length.fixed, false)}
              >
                {c("item.fixLength")}
              </Button>
            </div>
          )}
          {isAnswer && (
            <div className="flex shrink-0 justify-end gap-2 border-t bg-card p-2">
              <Button
                variant="outline"
                onClick={() => store.setPurpose(number, "edit", draft.original)}
              >
                {c("item.discardAnswer")}
              </Button>
              <Button onClick={() => void decide(store.forward(number))}>
                {c("item.sendAnswer")}
              </Button>
            </div>
          )}
        </>
      )}
    </div>
  )
}
