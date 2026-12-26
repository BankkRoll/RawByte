/**
 * The Intercept screen: what is held, what waits, and the item that the person decides about.
 */
import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import { Label } from "@rawbyte/ui/components/label"
import { Switch } from "@rawbyte/ui/components/switch"

import { useScreenActions } from "@/actions/action-context"
import { CommandButton } from "@/actions/command-button"
import type { LayoutSpec, PaneId } from "@/areas/layouts"
import { PaneTree } from "@/areas/pane-tree"
import { c } from "@/messages/capture"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { bytesOf } from "@/traffic/format/bytes"
import { formatCount } from "@/traffic/formats"

import { decide, reportFailure, useCaptureView } from "./capture-context"
import { ItemPane } from "./item-pane"
import type { ProxyOutput, SwitchSettings } from "./source"
import { type CaptureStore, type CaptureView, isHolding } from "./store"
import { WaitingQueue } from "./waiting-queue"

const ANSWERS = {
  http1:
    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 0\r\n\r\n",
  http2:
    ":status: 200\r\ncontent-type: text/plain\r\ncontent-length: 0\r\n\r\n",
} as const

/** Holds requests, responses and messages until the person has decided about them. */
export function InterceptScreen({
  store,
  layout,
  name,
}: {
  store: CaptureStore
  layout: LayoutSpec
  name: string
}) {
  const view = useCaptureView(store)
  const [shown, setShown] = React.useState<PaneId>("interceptQueue")
  useScreenActions(actionsOf(store, view))

  if (view.phase === "loading") return <LoadingState name={c("loading")} />
  if (view.phase === "failed") {
    return (
      <ErrorState
        title={c("readFailed")}
        reason={view.error ?? ""}
        code="capture.status"
        isDataSafe
        onRetry={() => void store.refresh()}
      />
    )
  }
  const { proxy } = view
  return (
    <div className="flex size-full min-h-0 flex-col">
      {proxy && <Switches store={store} proxy={proxy} />}
      <div className="min-h-0 flex-1">
        <PaneTree
          spec={layout}
          name={name}
          panes={{
            shown,
            onShownChange: setShown,
            content: {
              interceptQueue:
                view.items.length > 0 ? (
                  <WaitingQueue
                    store={store}
                    view={view}
                    onOpen={() => setShown("interceptMessage")}
                  />
                ) : (
                  <NothingWaits view={view} />
                ),
              interceptMessage:
                view.items.length > 0 ? (
                  <ItemPane store={store} view={view} />
                ) : undefined,
            },
          }}
        />
      </div>
    </div>
  )
}

function NothingWaits({ view }: { view: CaptureView }) {
  if (!view.proxy) {
    return (
      <EmptyState
        title={c("queue.off")}
        description={c("queue.offText")}
        action={<CommandButton action="proxy.start" variant="outline" />}
      />
    )
  }
  return isHolding(view.proxy.switches) ? (
    <EmptyState title={c("queue.empty")} description={c("queue.emptyText")} />
  ) : (
    <EmptyState
      title={c("queue.free")}
      description={c("queue.freeText")}
      action={<CommandButton action="intercept.toggle" variant="outline" />}
    />
  )
}

const SWITCHES = ["requests", "responses", "messages", "outside"] as const

function Switches({
  store,
  proxy,
}: {
  store: CaptureStore
  proxy: ProxyOutput
}) {
  const id = React.useId()
  const { switches, skip_hosts } = proxy
  const report = (error: unknown) => reportFailure("failed.hold", error)
  const change = (part: Partial<SwitchSettings>) =>
    void store.hold({ ...switches, ...part }).catch(report)
  return (
    <div
      role="group"
      aria-label={c("hold.label")}
      className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b bg-card px-(--pane-padding) py-1.5 text-xs"
    >
      {SWITCHES.map((name) => {
        // Without holding requests, those outside the scope cannot wait either.
        const isOff = name === "outside" && !switches.requests
        return (
          <span key={name} className="flex h-6 items-center gap-2">
            <Switch
              id={`${id}-${name}`}
              checked={switches[name] && !isOff}
              disabled={isOff}
              aria-describedby={
                name === "outside" ? `${id}-outside-text` : undefined
              }
              onCheckedChange={(isOn) => change({ [name]: isOn })}
            />
            <Label htmlFor={`${id}-${name}`} className="text-xs">
              {c(`hold.${name}`)}
            </Label>
          </span>
        )
      })}
      <span id={`${id}-outside-text`} hidden>
        {c("hold.outsideText")}
      </span>
      {skip_hosts.length > 0 && (
        <span className="ml-auto flex items-center gap-2 text-2xs text-muted-foreground">
          {c("hold.skipped", { count: formatCount(skip_hosts.length) })}
          <Button
            variant="outline"
            size="sm"
            onClick={() => void store.skipHosts([]).catch(report)}
          >
            {c("hold.clearSkipped")}
          </Button>
        </span>
      )}
    </div>
  )
}

/** The decisions about the item in view, with the reason for each that is not possible. */
function actionsOf(store: CaptureStore, view: CaptureView) {
  const item = view.items.find((known) => known.item === view.active)
  const number = item?.item ?? 0
  const draft = item && view.drafts.get(number)
  const isAnswering = draft?.purpose === "answer"
  const noItem =
    view.items.length === 0
      ? c("off.nothingWaits")
      : item
        ? undefined
        : c("off.chooseItem")
  const noRequest =
    noItem ?? (item?.kind === "request" ? undefined : c("off.requestOnly"))
  const isOpen = isAnswering ? c("off.answerOpen") : undefined
  return {
    "intercept.forward": {
      run: () => void decide(store.forward(number)),
      reason: noItem ?? isOpen,
    },
    "intercept.drop": {
      run: () => void decide(store.drop(number)),
      reason: noItem,
    },
    "intercept.editResponse": {
      run: () => void decide(store.editResponse(number)),
      reason: noRequest ?? isOpen,
    },
    "intercept.answer": {
      run: () =>
        store.setPurpose(
          number,
          "answer",
          bytesOf(ANSWERS[draft?.isHttp2 ? "http2" : "http1"])
        ),
      reason:
        noRequest ??
        (isAnswering
          ? c("off.answering")
          : draft
            ? undefined
            : c("off.loading")),
    },
    "intercept.forwardAll": {
      run: () => void decide(store.forwardAll()),
      reason: view.items.length === 0 ? c("off.nothingWaits") : undefined,
    },
  }
}
