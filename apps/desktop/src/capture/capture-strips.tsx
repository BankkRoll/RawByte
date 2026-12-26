/** What stands below the top bar while it concerns all traffic. Loaded when it is needed. */
import * as React from "react"
import { HandPalmIcon, StopIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"

import { ApprovalView } from "@/approval/approval-view"
import { ApprovalError } from "@/approval/source"
import { c } from "@/messages/capture"
import { formatCount } from "@/traffic/formats"

import { reportFailure } from "./capture-context"
import type { LeftOver } from "./source"
import {
  type CaptureStore,
  type CaptureView,
  isChanged,
  isLetGo,
} from "./store"
import { useQuestion } from "./use-question"

/** The pressed button may be gone, and the focus must not go with it. */
function focusWorkspace(): void {
  requestAnimationFrame(() => {
    if (document.activeElement === document.body) {
      document.getElementById("workspace")?.focus()
    }
  })
}

const STRIP =
  "flex max-h-1/2 shrink-0 flex-col gap-2 overflow-y-auto border-b px-(--pane-padding) py-2 text-xs/5"

/** Says that all traffic is stopped, and offers to allow it again. */
export function Stopped({
  store,
  closed,
}: {
  store: CaptureStore
  closed: number
}) {
  const { asked, approvals, ask } = useQuestion(store.source.approvals)
  const [isBusy, setIsBusy] = React.useState(false)
  const [isDenied, setIsDenied] = React.useState(false)
  const button = React.useRef<HTMLButtonElement>(null)
  const resume = async () => {
    setIsBusy(true)
    setIsDenied(false)
    try {
      await ask((onAsked) => store.source.resumeAll(onAsked))
      focusWorkspace()
    } catch (error) {
      if (error instanceof ApprovalError && error.kind === "denied") {
        setIsDenied(true)
      } else reportFailure("failed.resume", error)
      requestAnimationFrame(() => button.current?.focus())
    } finally {
      setIsBusy(false)
      void store.refresh()
    }
  }
  return (
    <section aria-label={c("stopped.label")} className={STRIP}>
      <div className="flex items-start gap-2">
        <StopIcon
          aria-hidden="true"
          weight="fill"
          className="mt-0.75 size-3.5 shrink-0 text-destructive"
        />
        <div role="status" className="min-w-0 flex-1">
          <p className="font-medium">{c("stopped.title")}</p>
          <p className="text-muted-foreground">
            {closed > 0 &&
              `${c("stopped.closed", { count: formatCount(closed) })} `}
            {c(isDenied ? "stopped.denied" : "stopped.text")}
          </p>
        </div>
        <Button
          ref={button}
          variant="outline"
          aria-disabled={isBusy || undefined}
          onClick={() => {
            if (!isBusy) void resume()
          }}
        >
          {c("stopped.resume")}
        </Button>
      </div>
      {asked !== null && (
        <ApprovalView
          key={asked}
          approval={{
            id: asked,
            sentence: c("stopped.question"),
            choices: ["once"],
          }}
          source={approvals}
          hasFocus
        />
      )}
    </section>
  )
}

/** Asks what happens to waiting items that are no longer held. */
export function Closing({
  store,
  view,
  next,
}: {
  store: CaptureStore
  view: CaptureView
  next: NonNullable<CaptureView["asksAbout"]>
}) {
  const first = React.useRef<HTMLButtonElement>(null)
  React.useEffect(() => {
    const before = document.activeElement
    first.current?.focus()
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus()
      else focusWorkspace()
    }
  }, [])
  const leaving = view.items.filter((item) => isLetGo(item, next))
  const hasEdits = leaving.some(({ item }) => {
    const draft = view.drafts.get(item)
    return draft !== undefined && isChanged(draft)
  })
  const answer = (whenOff: LeftOver) =>
    void store
      .hold(next, whenOff)
      .catch((error: unknown) => reportFailure("failed.hold", error))
  return (
    <section
      aria-label={c("closing.label")}
      className={STRIP}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return
        event.preventDefault()
        store.keepHolding()
      }}
    >
      <div className="flex flex-wrap items-center gap-2">
        <HandPalmIcon
          aria-hidden="true"
          className="size-3.5 shrink-0 text-info"
        />
        <p role="alert" className="min-w-48 flex-1">
          <span className="font-medium">
            {c("closing.title", { count: formatCount(leaving.length) })}
          </span>{" "}
          {c("closing.text")}
          {hasEdits && (
            <span className="text-warning"> {c("closing.edited")}</span>
          )}
        </p>
        <Button
          ref={first}
          variant="outline"
          onClick={() => store.keepHolding()}
        >
          {c("closing.keep")}
        </Button>
        <Button variant="outline" onClick={() => answer("drop")}>
          {c("closing.drop")}
        </Button>
        <Button variant="outline" onClick={() => answer("forward")}>
          {c("closing.forward")}
        </Button>
      </div>
    </section>
  )
}
