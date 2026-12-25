import * as React from "react"
import {
  ArrowClockwiseIcon,
  ArrowCounterClockwiseIcon,
  DotsSixVerticalIcon,
  DotsThreeIcon,
  TrashIcon,
  WarningIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Badge } from "@rawbyte/ui/components/badge"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { Switch } from "@rawbyte/ui/components/switch"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { CommandButton } from "@/actions/command-button"
import { t } from "@/messages"
import { d } from "@/messages/decoder"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"

import { BytesPreview } from "./bytes-view"
import { copyOutput } from "./copy"
import { useDecoderState } from "./decoder-context"
import { nameOf, problemText } from "./describe"
import { Guesses } from "./guesses"
import { ParamFields } from "./param-fields"
import { isText } from "./readable"
import type { StepResult, Transform } from "./source"
import type { Step } from "./steps"
import type { DecoderStore, StepState } from "./store"
import { useReorder } from "./use-reorder"

/** The group whose transforms read a meaning into a number or an identifier. */
const GUESSING_GROUP = "time_and_identity"

/** The transforms in order, each with its parameters and its output. */
export function StepsPane({
  store,
  onShow,
  onUseAsInput,
}: {
  store: DecoderStore
  /** Shows the output of a step in the output pane. */
  onShow: (id: number) => void
  onUseAsInput: (place: number) => void
}) {
  const state = useDecoderState(store)
  const { steps, results, library, listError, runError, origin } = state
  const [news, setNews] = React.useState("")
  const headRef = React.useRef<HTMLHeadingElement>(null)

  const move = (id: number, to: number) => {
    const step = steps.find((candidate) => candidate.id === id)
    const target = Math.min(steps.length - 1, Math.max(0, to))
    if (!step || steps.indexOf(step) === target) return
    store.moveStep(id, target)
    setNews(
      d("steps.moved", {
        name: nameOf(step.transform),
        place: target + 1,
        count: steps.length,
      })
    )
  }
  const { listRef, drag, cancel, handleProps } = useReorder(move)

  const lastCount = React.useRef(steps.length)
  React.useEffect(() => {
    if (steps.length > lastCount.current) {
      listRef.current?.lastElementChild?.scrollIntoView({ block: "nearest" })
    }
    lastCount.current = steps.length
  }, [steps, listRef])

  if (listError !== null) {
    return (
      <ErrorState
        title={d("library.failed")}
        reason={inert(listError)}
        code="transform.list"
        isDataSafe
        onRetry={() => store.load()}
      />
    )
  }
  if (!library) return <LoadingState name={d("library.loading")} />

  const remove = (step: Step, place: number) => {
    store.removeStep(step.id)
    setNews(d("steps.removed", { name: nameOf(step.transform) }))
    // The next step takes its place, so the keyboard can go on from there.
    requestAnimationFrame(() => {
      const handles =
        listRef.current?.querySelectorAll<HTMLElement>("[data-handle]")
      const next = handles?.[Math.min(place, handles.length - 1)]
      ;(next ?? headRef.current)?.focus()
    })
  }

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex h-8 shrink-0 items-center gap-1 border-b px-2 text-2xs text-muted-foreground">
        <h3
          ref={headRef}
          tabIndex={-1}
          className="flex min-w-0 flex-1 items-center gap-2 outline-none"
        >
          {origin ? (
            <OriginName store={store} />
          ) : (
            <span className="truncate">
              {d("steps.count", { count: steps.length })}
            </span>
          )}
        </h3>
        <ActionButton
          label={d("steps.undo")}
          variant="ghost"
          size="icon-sm"
          unavailable={
            state.canUndo ? undefined : t("unavailable.nothingToUndo")
          }
          onClick={() => store.undo()}
        >
          <ArrowCounterClockwiseIcon />
        </ActionButton>
        <ActionButton
          label={d("steps.redo")}
          variant="ghost"
          size="icon-sm"
          unavailable={
            state.canRedo ? undefined : t("unavailable.nothingToRedo")
          }
          onClick={() => store.redo()}
        >
          <ArrowClockwiseIcon />
        </ActionButton>
        <ActionButton
          label={d("steps.clear")}
          variant="ghost"
          size="icon-sm"
          unavailable={steps.length === 0 ? d("steps.emptyTitle") : undefined}
          onClick={() => store.clearSteps()}
        >
          <TrashIcon />
        </ActionButton>
      </div>
      <p role="status" className="sr-only">
        {news}
      </p>
      {runError && (
        <div role="alert" className="shrink-0">
          <Notice isWarning>
            {runError.kind === "tooLarge"
              ? d("steps.tooLarge", {
                  size: formatSize(state.input.length),
                  limit: formatSize(store.source.maxInput),
                })
              : runError.kind === "tooManySteps"
                ? d("steps.tooMany", { limit: store.source.maxSteps })
                : d("steps.runFailed", { reason: inert(runError.reason) })}
          </Notice>
          {runError.kind === "failed" && (
            <Button
              variant="outline"
              size="xs"
              className="m-1"
              onClick={() => store.retry()}
            >
              {d("steps.retry")}
            </Button>
          )}
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        {steps.length === 0 ? (
          <div className="border-b py-4">
            <EmptyState
              title={d("steps.emptyTitle")}
              description={d("steps.empty")}
              action={
                <CommandButton action="decoder.addStep" variant="outline" />
              }
            />
          </div>
        ) : (
          <ol
            ref={listRef}
            aria-label={d("steps.list")}
            className="flex flex-col gap-2 p-2"
          >
            {steps.map((step, place) => {
              const from = drag
                ? steps.findIndex(({ id }) => id === drag.id)
                : -1
              const isTarget = drag?.to === place
              return (
                <StepCard
                  key={step.id}
                  store={store}
                  step={step}
                  place={place}
                  count={steps.length}
                  state={results[place] ?? { status: "running" }}
                  transform={library.get(step.transform)}
                  isDragged={drag?.id === step.id}
                  dropEdge={
                    !isTarget || from === place
                      ? null
                      : place < from
                        ? "top"
                        : "bottom"
                  }
                  handle={{
                    ...handleProps(step.id, place),
                    onKeyDown: (event) => {
                      if (event.key === "Escape" && drag) cancel()
                      else if (event.key === "ArrowUp") move(step.id, place - 1)
                      else if (event.key === "ArrowDown") {
                        move(step.id, place + 1)
                      } else return
                      event.preventDefault()
                    },
                  }}
                  onMove={(to) => move(step.id, to)}
                  onRemove={() => remove(step, place)}
                  onShow={() => onShow(step.id)}
                  onUseAsInput={() => onUseAsInput(place)}
                />
              )
            })}
          </ol>
        )}
        <Guesses store={store} />
      </div>
    </div>
  )
}

/** The saved chain that the steps came from, and whether they still are the same. */
function OriginName({ store }: { store: DecoderStore }) {
  const { origin } = useDecoderState(store)
  if (!origin) return null
  const isChanged =
    JSON.stringify(store.savedSteps()) !== JSON.stringify(origin.steps)
  return (
    <>
      <UntrustedText
        text={origin.name}
        limit={100}
        className="truncate text-foreground"
      />
      <span className="shrink-0">
        {d("steps.version", { version: origin.version })}
        {isChanged && `, ${d("steps.changed")}`}
      </span>
    </>
  )
}

function StepCard({
  store,
  step,
  place,
  count,
  state,
  transform,
  isDragged,
  dropEdge,
  handle,
  onMove,
  onRemove,
  onShow,
  onUseAsInput,
}: {
  store: DecoderStore
  step: Step
  place: number
  count: number
  state: StepState
  transform: Transform | undefined
  isDragged: boolean
  /** The edge at which the dragged step would land. */
  dropEdge: "top" | "bottom" | null
  handle: React.ComponentProps<"button">
  onMove: (to: number) => void
  onRemove: () => void
  onShow: () => void
  onUseAsInput: () => void
}) {
  const name = nameOf(step.transform)
  const isDone = state.status === "done"
  const isBad = state.status === "failed" || state.status === "blocked"
  return (
    <li
      data-step={step.id}
      data-status={state.status}
      className={cn(
        "relative min-w-0 border bg-background",
        isBad && "border-destructive",
        isDragged && "opacity-50"
      )}
    >
      {dropEdge !== null && (
        <span
          aria-hidden="true"
          className={cn(
            "absolute inset-x-0 h-0.5 bg-primary",
            dropEdge === "top" ? "-top-1.5" : "-bottom-1.5"
          )}
        />
      )}
      <div className="flex min-h-8 flex-wrap items-center gap-x-2 gap-y-1 border-b bg-card py-1 pr-1">
        <button
          type="button"
          data-handle=""
          aria-label={d("steps.move", { name, place: place + 1, count })}
          title={d("steps.moveHint")}
          className="flex h-6 w-7 shrink-0 cursor-grab touch-none items-center justify-center text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring active:cursor-grabbing"
          {...handle}
        >
          <DotsSixVerticalIcon className="size-4" />
        </button>
        <span className="w-4 shrink-0 text-right text-2xs text-muted-foreground tabular-nums">
          {place + 1}
        </span>
        <Switch
          size="sm"
          checked={step.isOn}
          aria-label={d("steps.on", { name })}
          onCheckedChange={(isOn) => store.setOn(step.id, isOn)}
        />
        <span
          className={cn(
            "min-w-24 flex-1 truncate font-medium",
            !step.isOn && "text-muted-foreground"
          )}
          title={name}
        >
          {name}
        </span>
        {isDone && (
          <span className="shrink-0 text-2xs text-muted-foreground tabular-nums">
            {formatSize(state.result.size)}
          </span>
        )}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={d("steps.menu", { place: place + 1 })}
            >
              <DotsThreeIcon weight="bold" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-56">
            <DropdownMenuItem disabled={!isDone} onSelect={onShow}>
              {d("steps.show")}
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!isDone} onSelect={onUseAsInput}>
              {d("steps.useAsInput")}
            </DropdownMenuItem>
            {(["Text", "Base64", "Hex"] as const).map((form) => (
              <DropdownMenuItem
                key={form}
                disabled={!isDone}
                onSelect={() =>
                  void copyOutput(
                    store,
                    place,
                    form === "Text" ? "text" : form === "Hex" ? "hex" : "base64"
                  )
                }
              >
                {d(`output.copy${form}`)}
              </DropdownMenuItem>
            ))}
            <DropdownMenuSeparator />
            <DropdownMenuItem
              disabled={place === 0}
              onSelect={() => onMove(place - 1)}
            >
              {d("steps.moveUp")}
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={place === count - 1}
              onSelect={() => onMove(place + 1)}
            >
              {d("steps.moveDown")}
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={onRemove}>
              {d("steps.remove")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {transform && <Cautions transform={transform} />}
      {transform && transform.params.length > 0 && (
        <ParamFields store={store} step={step} params={transform.params} />
      )}
      <StepOutput state={state} place={place} />
    </li>
  )
}

/** What to know before trusting the result: outdated, one reading of many, or not reversible. */
function Cautions({ transform }: { transform: Transform }) {
  const { legacy, lossy, group } = transform
  const cautions = [
    legacy === null ? null : [d("steps.legacy"), inert(legacy, 300)],
    group === GUESSING_GROUP ? [d("steps.guess"), d("steps.guessText")] : null,
    lossy ? [d("steps.lossy"), d("steps.lossyText")] : null,
  ].filter((caution) => caution !== null)
  if (cautions.length === 0) return null
  return (
    <ul className="flex flex-col gap-1 border-b p-2 text-2xs/4">
      {cautions.map(([label, text]) => (
        <li key={label} className="flex flex-wrap items-baseline gap-x-2">
          <Badge variant="outline">{label}</Badge>
          <span className="min-w-0 flex-1 basis-40 text-muted-foreground">
            {text}
          </span>
        </li>
      ))}
    </ul>
  )
}

function StepOutput({ state, place }: { state: StepState; place: number }) {
  if (state.status === "done") {
    return <StepPreview result={state.result} place={place} />
  }
  if (state.status === "failed" || state.status === "blocked") {
    return (
      <p
        role="alert"
        className="flex items-start gap-2 p-2 text-xs/5 text-destructive"
      >
        <WarningIcon aria-hidden="true" className="mt-1 size-3 shrink-0" />
        <span className="min-w-0 wrap-anywhere">
          {state.status === "failed" ? (
            <>
              {d("steps.failed")}
              {": "}
              <UntrustedText text={state.reason} limit={500} />
            </>
          ) : (
            problemText(state.problem)
          )}
        </span>
      </p>
    )
  }
  return (
    <p className="p-2 text-2xs/4 text-muted-foreground">
      {d(`steps.${state.status}`)}
    </p>
  )
}

function StepPreview({ result, place }: { result: StepResult; place: number }) {
  const { bytes, size, isCut } = result
  const mode = React.useMemo(
    () => (isText(bytes, isCut) ? "text" : "hex"),
    [bytes, isCut]
  )
  if (size === 0) {
    return (
      <p className="p-2 text-2xs/4 text-muted-foreground">
        {d("steps.noOutput")}
      </p>
    )
  }
  return (
    <>
      <BytesPreview
        bytes={bytes}
        label={d("steps.preview", { place: place + 1 })}
        mode={mode}
      />
      {isCut && (
        <p className="border-t px-2 py-0.5 text-2xs/4 text-muted-foreground">
          {d("steps.previewCut", {
            shown: formatSize(bytes.length),
            size: formatSize(size),
          })}
        </p>
      )}
    </>
  )
}
