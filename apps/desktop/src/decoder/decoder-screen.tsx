import * as React from "react"
import { toast } from "sonner"

import { useScreenActions } from "@/actions/action-context"
import type { LayoutSpec, PaneId } from "@/areas/layouts"
import { PaneTree } from "@/areas/pane-tree"
import { useEngineStatus } from "@/engine/status"
import { t } from "@/messages"
import { d } from "@/messages/decoder"

import { AddDialog } from "./add-dialog"
import { OpenDialog, SaveDialog } from "./chain-dialogs"
import { CompareDialog } from "./compare-dialog"
import { useDecoderState } from "./decoder-context"
import { nameOf } from "./describe"
import { GUESSES_ID } from "./guesses"
import { InputPane } from "./input-pane"
import { OutputPane } from "./output-pane"
import { StepsPane } from "./steps-pane"
import type { DecoderStore } from "./store"

type DialogName = "add" | "compare" | "save" | "open"

const say = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

/** The Decoder: an input, the transforms in order with their results, and the output. */
export function DecoderScreen({
  store,
  layout,
  name,
}: {
  store: DecoderStore
  layout: LayoutSpec
  name: string
}) {
  const state = useDecoderState(store)
  const { input, steps, results, library, transforms } = state
  const engineStatus = useEngineStatus()
  const [dialog, setDialog] = React.useState<DialogName | null>(null)
  const [shownPane, setShownPane] = React.useState<PaneId>("decoderInput")
  const [shownStep, setShownStep] = React.useState<number | null>(null)
  const { chains } = store.source

  // The list is asked for again when the engine comes back.
  React.useEffect(() => store.load(), [store, engineStatus])

  const takeOutput = async (place: number) => {
    try {
      store.setInput(await store.readAll(place, new AbortController().signal))
    } catch (error) {
      toast.error(d("output.failed"), { description: say(error) })
    }
  }
  const swap = async () => {
    try {
      await store.swap(new AbortController().signal)
      toast.success(d("swap.done"))
    } catch (error) {
      toast.error(d("swap.failed"), { description: say(error) })
    }
  }

  const notLoaded = library ? undefined : d("library.failed")
  const blocker = store.swapBlocker()
  const swapReason = () => {
    if (!steps.some(({ isOn }) => isOn)) return d("swap.noSteps")
    if (blocker) {
      return d("swap.noInverse", { name: nameOf(blocker.transform) })
    }
    return store.canSwap() ? undefined : d("swap.notReady")
  }
  const saveReason = () => {
    if (!chains) return d("save.unavailable")
    if (steps.length === 0) return d("save.noSteps")
    const isUnfinished = results.some(
      (result) =>
        result.status === "blocked" &&
        (result.problem.kind === "number" || result.problem.kind === "choice")
    )
    return isUnfinished ? d("save.unfinished") : undefined
  }
  const opens = (which: DialogName, reason?: string) => ({
    run: () => setDialog(which),
    reason,
  })
  useScreenActions({
    "decoder.addStep": opens("add", notLoaded),
    "decoder.detect": {
      run: () => {
        setShownPane("decoderSteps")
        requestAnimationFrame(() => {
          const heading = document.getElementById(GUESSES_ID)
          heading?.focus()
          heading?.scrollIntoView({ block: "nearest" })
        })
      },
      reason:
        notLoaded ?? (input.length === 0 ? t("empty.decoderInput") : undefined),
    },
    "decoder.swap": { run: () => void swap(), reason: swapReason() },
    "decoder.compare": opens("compare"),
    "decoder.save": opens("save", saveReason()),
    "decoder.openChain": opens(
      "open",
      chains ? notLoaded : d("save.unavailable")
    ),
    "project.undo": {
      run: () => store.undo(),
      reason: state.canUndo ? undefined : t("unavailable.nothingToUndo"),
    },
    "project.redo": {
      run: () => store.redo(),
      reason: state.canRedo ? undefined : t("unavailable.nothingToRedo"),
    },
  })

  const close = () => setDialog(null)
  return (
    <>
      <PaneTree
        spec={layout}
        name={name}
        panes={{
          shown: shownPane,
          onShownChange: setShownPane,
          content: {
            decoderInput: <InputPane store={store} />,
            decoderSteps: (
              <StepsPane
                store={store}
                onShow={(id) => {
                  setShownStep(id)
                  setShownPane("decoderOutput")
                }}
                onUseAsInput={(place) => void takeOutput(place)}
              />
            ),
            decoderOutput: (
              <OutputPane
                store={store}
                shownStep={shownStep}
                onShowLast={() => setShownStep(null)}
              />
            ),
          },
        }}
      />
      {dialog === "add" && (
        <AddDialog
          transforms={transforms}
          onAdd={(transform) => {
            store.addStep(transform)
            setShownStep(null)
            setShownPane("decoderSteps")
            close()
          }}
          onClose={close}
        />
      )}
      {dialog === "compare" && <CompareDialog store={store} onClose={close} />}
      {dialog === "save" && chains && (
        <SaveDialog store={store} chains={chains} onClose={close} />
      )}
      {dialog === "open" && chains && (
        <OpenDialog store={store} chains={chains} onClose={close} />
      )}
    </>
  )
}
