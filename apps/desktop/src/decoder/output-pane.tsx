import * as React from "react"
import { CopyIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"

import { d } from "@/messages/decoder"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { runInSlices } from "@/traffic/format/slices"
import { formatCount, formatSize } from "@/traffic/formats"
import { treeOf } from "@/traffic/inspector/body-kind"
import { Notice } from "@/traffic/inspector/notice"
import { TreeView } from "@/traffic/inspector/tree-view"
import { useLoaded } from "@/traffic/use-loaded"

import { BytesView, documentOf } from "./bytes-view"
import { copyOutput } from "./copy"
import { useDecoderState } from "./decoder-context"
import { nameOf } from "./describe"
import { isText, treeKind } from "./readable"
import type { StepResult } from "./source"
import type { DecoderStore } from "./store"

const FORMS = ["text", "hex", "tree"] as const
type Form = (typeof FORMS)[number]

/** Largest input of the tree, in bytes. */
const TREE_BYTES = 4_194_304

/**
 * The whole output of one step.
 *
 * @param props.shownStep The step that was chosen, or null for the last one with a result.
 */
export function OutputPane({
  store,
  shownStep,
  onShowLast,
}: {
  store: DecoderStore
  shownStep: number | null
  onShowLast: () => void
}) {
  const { steps, results, isRunning, runError, library } =
    useDecoderState(store)
  const [chosen, setChosen] = React.useState<Form | null>(null)
  const last = store.lastOutput()
  const chosenPlace = steps.findIndex(({ id }) => id === shownStep)
  const isChosen = chosenPlace >= 0 && store.resultOf(chosenPlace) !== null
  const place = isChosen ? chosenPlace : last
  const result = place === null ? null : store.resultOf(place)
  const step = place === null ? undefined : steps[place]

  if (place === null || !result || !step) {
    return library && isRunning && runError === null && steps.length > 0 ? (
      <LoadingState name={d("output.loading")} />
    ) : (
      <EmptyState
        title={d("output.emptyTitle")}
        description={d("output.empty")}
      />
    )
  }
  const isReadable = isText(result.bytes, result.isCut)
  const form = chosen ?? (isReadable ? "text" : "hex")
  const hasProblem = results.some(
    ({ status }) =>
      status === "failed" || status === "blocked" || status === "waiting"
  )
  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex min-h-8 shrink-0 flex-wrap items-center gap-x-2 border-b px-2">
        <ToggleGroup
          type="single"
          size="sm"
          value={form}
          aria-label={d("output.view")}
          onValueChange={(value) => {
            const next = FORMS.find((known) => known === value)
            if (next) setChosen(next)
          }}
        >
          {FORMS.map((known) => (
            <ToggleGroupItem key={known} value={known}>
              {d(`output.${known}`)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <span
          data-testid="decoder-output-name"
          className="min-w-0 flex-1 truncate text-right text-2xs text-muted-foreground"
        >
          {d("output.of", { place: place + 1, name: nameOf(step.transform) })}
        </span>
        <span
          data-testid="decoder-output-size"
          className="shrink-0 text-2xs text-muted-foreground tabular-nums"
        >
          {formatSize(result.size)}
        </span>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={d("output.copy")}
            >
              <CopyIcon />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-48">
            <DropdownMenuItem
              onSelect={() => void copyOutput(store, place, "text")}
            >
              {d("output.copyText")}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() => void copyOutput(store, place, "base64")}
            >
              {d("output.copyBase64")}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() => void copyOutput(store, place, "hex")}
            >
              {d("output.copyHex")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {isChosen && place !== last && (
        <div className="shrink-0 border-b p-1">
          <Button variant="outline" size="xs" onClick={onShowLast}>
            {d("output.showLast")}
          </Button>
        </div>
      )}
      {hasProblem && !isChosen && (
        <Notice isWarning>{d("output.earlier")}</Notice>
      )}
      {!isReadable && form === "text" && (
        <Notice isWarning>{d("output.notText")}</Notice>
      )}
      <div className="min-h-0 flex-1">
        {result.size === 0 ? (
          <EmptyState
            title={d("output.zeroTitle")}
            description={d("output.zero")}
          />
        ) : (
          <Result
            // A new result starts at its first part, and never shows bytes of the old one.
            key={`${step.id} ${form}`}
            store={store}
            place={place}
            result={result}
            form={form}
          />
        )}
      </div>
    </div>
  )
}

function Result({
  store,
  place,
  result,
  form,
}: {
  store: DecoderStore
  place: number
  result: StepResult
  form: Form
}) {
  const [shown, setShown] = React.useState({ result, number: 0 })
  if (shown.result !== result) setShown({ result, number: shown.number + 1 })
  const name = String(shown.result === result ? shown.number : shown.number + 1)
  const document = React.useMemo(
    () =>
      documentOf(result.size, (offset, length, signal) =>
        store.readOutput(place, offset, length, signal)
      ),
    [store, place, result]
  )
  const label = d("output.label")
  return form === "tree" ? (
    <OutputTree store={store} place={place} result={result} name={name} />
  ) : (
    <BytesView name={name} document={document} label={label} mode={form} />
  )
}

function OutputTree({
  store,
  place,
  result,
  name,
}: {
  store: DecoderStore
  place: number
  result: StepResult
  name: string
}) {
  const { value, error, retry } = useLoaded(`tree ${name}`, async (signal) => {
    const bytes = await store.readOutput(place, 0, TREE_BYTES, signal)
    const kind = treeKind(bytes)
    return kind === null ? null : await runInSlices(treeOf(kind, bytes), signal)
  })
  if (error !== null) {
    return (
      <ErrorState
        title={d("output.failed")}
        reason={error}
        code="transform.run"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (value === undefined) return <LoadingState name={d("output.loading")} />
  if (value === null || value.nodes.length === 0) {
    return (
      <EmptyState
        title={d("output.noTreeTitle")}
        description={d("output.noTree")}
      />
    )
  }
  const isPart = result.size > TREE_BYTES
  return (
    <div className="flex size-full min-h-0 flex-col">
      {isPart && (
        <Notice>
          {d("output.treeLimit", { size: formatSize(TREE_BYTES) })}
        </Notice>
      )}
      {value.isCut && (
        <Notice>
          {d("output.treeCut", { count: formatCount(value.nodes.length) })}
        </Notice>
      )}
      {value.isBroken && !isPart && (
        <Notice isWarning>{d("output.treeBroken")}</Notice>
      )}
      <div className="min-h-0 flex-1">
        <TreeView tree={value} label={d("output.tree")} />
      </div>
    </div>
  )
}
