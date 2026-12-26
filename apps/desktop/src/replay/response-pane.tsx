import * as React from "react"
import { WarningIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { r } from "@/messages/replay"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { Status } from "@/traffic/cells"
import { formatDuration, formatSize } from "@/traffic/formats"
import { DetailsView } from "@/traffic/inspector/details-view"
import { MessagePane } from "@/traffic/inspector/message-pane"
import type { ExchangeId } from "@/traffic/source"
import type { Traffic } from "@/traffic/traffic-context"
import { useLoaded } from "@/traffic/use-loaded"

import { rowOf } from "./compare-versions"
import { FrameList } from "./frame-list"
import { answerOf, sentText } from "./names"
import { useTabState } from "./replay-context"
import type { Hop, ReplaySource, Version } from "./source"
import type { TabWork } from "./tab-work"

const VIEWS = ["response", "request", "frames", "details"] as const

/** One part of a result. */
export type ResponseView = (typeof VIEWS)[number]

/** The version that belongs to what the request pane shows. */
export function useShownVersion(work: TabWork): Version | null {
  const { versions, shown, base } = useTabState(work)
  const id = shown?.id ?? base
  return versions.find((version) => version.id === id) ?? null
}

/** The result of a version: how it ended, how it differs from the one before, and the messages. */
export function ResponsePane({
  source,
  traffic,
  work,
  view,
  onViewChange,
}: {
  source: ReplaySource
  traffic: Traffic
  work: TabWork
  view: ResponseView
  onViewChange: (view: ResponseView) => void
}) {
  const version = useShownVersion(work)
  const { versions, hasAllVersions, versionsError } = useTabState(work)
  if (!version) {
    return hasAllVersions || versionsError !== null ? (
      <EmptyState description={r("response.none")} />
    ) : (
      <LoadingState name={r("response.loading")} />
    )
  }
  return (
    <Result
      key={version.id}
      source={source}
      traffic={traffic}
      version={version}
      before={versions.find(({ id }) => id === version.parent) ?? null}
      view={view}
      onViewChange={onViewChange}
    />
  )
}

function Result({
  source,
  traffic,
  version,
  before,
  view,
  onViewChange,
}: {
  source: ReplaySource
  traffic: Traffic
  version: Version
  before: Version | null
  view: ResponseView
  onViewChange: (view: ResponseView) => void
}) {
  const panelId = React.useId()
  const [chosen, setChosen] = React.useState<ExchangeId | null>(null)
  const answer = answerOf(version)
  const exchange = chosen ?? answer?.exchange ?? null
  const views = VIEWS.filter(
    (known) => known !== "frames" || version.conversation !== null
  )
  const active = views.includes(view) ? view : "response"
  const loaded = useLoaded(exchange, async (signal) => {
    const id = exchange ?? answer?.exchange
    if (!id) throw new Error(r("response.notStored"))
    const [message, row] = await Promise.all([
      traffic.source.get(id, signal),
      rowOf(traffic.source, id, signal),
    ])
    return { message, row }
  })

  return (
    <div className="flex size-full min-h-0 flex-col">
      <Summary version={version} before={before} />
      {version.outcome !== "answered" && <Ending version={version} />}
      {version.hops.length > 1 && (
        <Hops hops={version.hops} shown={exchange} onShow={setChosen} />
      )}
      <Tabs
        value={active}
        onValueChange={(value) => {
          const next = VIEWS.find((known) => known === value)
          if (next) onViewChange(next)
        }}
        className="no-scrollbar h-8 min-w-0 shrink-0 overflow-x-auto border-b"
      >
        <TabsList
          variant="line"
          aria-label={r("response.views")}
          className="h-full! px-1"
        >
          {views.map((known) => (
            <TabsTrigger key={known} value={known} aria-controls={panelId}>
              {r(`response.${known}`)}
            </TabsTrigger>
          ))}
        </TabsList>
      </Tabs>
      <div
        id={panelId}
        role="tabpanel"
        aria-label={r(`response.${active}`)}
        className="min-h-0 flex-1"
      >
        {exchange === null ? (
          <EmptyState description={r("response.notStored")} />
        ) : loaded.error !== null ? (
          <ErrorState
            title={r("response.failed")}
            reason={inert(loaded.error)}
            code="traffic.get"
            isDataSafe
            onRetry={loaded.retry}
          />
        ) : !loaded.value ? (
          <LoadingState name={r("response.loading")} />
        ) : active === "frames" ? (
          <FrameList key={exchange} source={source} exchange={exchange} />
        ) : active === "details" ? (
          <DetailsView
            source={traffic.source}
            row={loaded.value.row}
            onOpen={setChosen}
          />
        ) : (
          <MessagePane
            key={`${exchange} ${active}`}
            traffic={traffic}
            id={exchange}
            side={active}
            message={loaded.value.message[active]}
          />
        )}
      </div>
    </div>
  )
}

/** Says how one number differs from the version before. */
function difference(
  now: number | null,
  old: number | null,
  words: readonly [
    same: "response.sameSize" | "response.sameTime",
    more: "response.larger" | "response.slower",
    less: "response.smaller" | "response.faster",
  ],
  format: (value: number) => string
): string | null {
  if (now === null || old === null) return null
  if (now === old) return r(words[0])
  const values = {
    size: format(Math.abs(now - old)),
    time: format(Math.abs(now - old)),
  }
  return r(words[now > old ? 1 : 2], values)
}

function Summary({
  version,
  before,
}: {
  version: Version
  before: Version | null
}) {
  const now = answerOf(version)
  const { status = null, size = null, duration_ms: duration = null } = now ?? {}
  const old = before && answerOf(before)
  const changes = old
    ? [
        old.status !== null && status !== null
          ? old.status === status
            ? r("response.sameStatus")
            : r("response.status", { before: old.status })
          : null,
        difference(
          size,
          old.size,
          ["response.sameSize", "response.larger", "response.smaller"],
          formatSize
        ),
        difference(
          duration,
          old.duration_ms,
          ["response.sameTime", "response.slower", "response.faster"],
          formatDuration
        ),
      ].filter((text) => text !== null)
    : []
  return (
    <div
      data-testid="result"
      className="flex min-h-8 shrink-0 flex-wrap items-center gap-x-3 border-b px-2 py-1 text-xs/5"
    >
      <h3 className="font-medium">
        {r("response.version", { number: version.number })}
      </h3>
      {status !== null && <Status status={status} />}
      {size !== null && (
        <span className="tabular-nums">{formatSize(size)}</span>
      )}
      {duration !== null && (
        <span className="tabular-nums">{formatDuration(duration)}</span>
      )}
      {before && changes.length > 0 && (
        <span
          role="group"
          aria-label={r("response.difference", { number: before.number })}
          title={r("response.difference", { number: before.number })}
          className="min-w-0 text-2xs text-muted-foreground"
        >
          {changes.join(", ")}
        </span>
      )}
    </div>
  )
}

function Ending({ version }: { version: Version }) {
  const isCancelled = version.outcome === "cancelled"
  return (
    <div
      role="note"
      data-testid="ending"
      className="flex shrink-0 items-start gap-2 border-b bg-card px-2 py-1 text-xs/5"
    >
      <WarningIcon
        aria-hidden="true"
        className="mt-1 size-3 shrink-0 text-warning"
      />
      <span className="min-w-0 wrap-anywhere">
        <span className="font-medium">
          {r(isCancelled ? "response.cancelledTitle" : "response.failedTitle")}
        </span>
        {version.reason !== null && (
          <>
            {": "}
            <UntrustedText text={version.reason} limit={500} />
          </>
        )}
        <span className="block text-2xs text-muted-foreground">
          {`${sentText(version.sent)} ${r("response.kept")}`}
        </span>
      </span>
    </div>
  )
}

function Hops({
  hops,
  shown,
  onShow,
}: {
  hops: readonly Hop[]
  shown: ExchangeId | null
  onShow: (id: ExchangeId) => void
}) {
  return (
    <ol
      aria-label={r("response.hops")}
      className="max-h-32 shrink-0 overflow-y-auto border-b"
    >
      {hops.map(({ exchange, url, status, blocked }, index) => (
        <li
          key={index}
          className="flex min-h-7 items-center gap-2 border-b px-2 py-0.5 text-2xs/4 last:border-b-0"
        >
          <span className="shrink-0 text-muted-foreground tabular-nums">
            {index + 1}
          </span>
          <span className="min-w-0 flex-1 wrap-anywhere">
            <UntrustedText text={url} limit={300} />
            {blocked !== null && (
              <span className="block text-destructive">
                {r("response.hopBlocked", { reason: inert(blocked, 300) })}
              </span>
            )}
          </span>
          {status !== null && <Status status={status} />}
          {exchange !== null && (
            <Button
              variant="outline"
              size="xs"
              aria-pressed={exchange === shown}
              aria-label={r("response.hopOpen", { number: index + 1 })}
              onClick={() => onShow(exchange)}
            >
              {r("response.hopShow")}
            </Button>
          )}
        </li>
      ))}
    </ol>
  )
}
