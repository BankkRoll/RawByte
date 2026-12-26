import * as React from "react"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { t } from "@/messages"
import { c } from "@/messages/capture"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"

import { Method, Status } from "../cells"
import { urlOf } from "../copy/table"
import type { ExchangeId, SideInput, TrafficRow } from "../source"
import { Split } from "../split"
import type { Traffic } from "../traffic-context"
import type { ChangeHistory } from "../change-history"
import { useLoaded } from "../use-loaded"
import { DetailsView } from "./details-view"
import { MessagePane } from "./message-pane"
import { MessagesView } from "./messages-view"
import { NotesView } from "./notes-view"

const TABS = ["message", "stream", "details", "notes"] as const

/** The status with which a server accepts a WebSocket. */
const SWITCHING_PROTOCOLS = 101

/** Shows the exchange that the keyboard is on. */
export function Inspector({
  traffic,
  row,
  revision,
  history,
  onOpen,
}: {
  traffic: Traffic
  row: TrafficRow | null
  revision: number
  history: ChangeHistory
  onOpen: (id: ExchangeId) => void
}) {
  const panelId = React.useId()
  const [chosen, setTab] = React.useState<(typeof TABS)[number]>("message")
  const hasStream = row?.status === SWITCHING_PROTOCOLS
  const tab = chosen === "stream" && !hasStream ? "message" : chosen
  const nameOf = (known: (typeof TABS)[number]) =>
    known === "stream" ? c("messages.tab") : t(`inspector.${known}`)
  return (
    <section
      aria-label={t("inspector.label")}
      data-pane="inspector"
      className="flex size-full min-h-0 min-w-0 flex-col"
    >
      {row === null ? (
        <EmptyState
          title={t("inspector.nothingTitle")}
          description={t("inspector.nothing")}
        />
      ) : (
        <>
          <div className="flex h-8 shrink-0 items-center gap-2 border-b px-2 text-xs">
            <Tabs
              value={tab}
              onValueChange={(value) => {
                const next = TABS.find((known) => known === value)
                if (next) setTab(next)
              }}
              className="h-full shrink-0"
            >
              <TabsList
                variant="line"
                aria-label={t("inspector.tabs")}
                className="h-full!"
              >
                {TABS.filter((known) => known !== "stream" || hasStream).map(
                  (known) => (
                    <TabsTrigger
                      key={known}
                      value={known}
                      aria-controls={panelId}
                    >
                      {nameOf(known)}
                    </TabsTrigger>
                  )
                )}
              </TabsList>
            </Tabs>
            <h2 className="flex min-w-0 flex-1 items-center gap-2">
              <span className="shrink-0">
                <Method method={row.traffic.untrusted_content.method} />
              </span>
              <UntrustedText text={urlOf(row)} hasTitle className="truncate" />
            </h2>
            {row.status !== null && <Status status={row.status} />}
          </div>
          <div
            id={panelId}
            role="tabpanel"
            aria-label={nameOf(tab)}
            className="min-h-0 flex-1"
          >
            {tab === "message" ? (
              <Messages traffic={traffic} row={row} />
            ) : tab === "stream" ? (
              <MessagesView
                key={row.id}
                source={traffic.source}
                id={row.id}
                revision={revision}
              />
            ) : tab === "details" ? (
              <DetailsView source={traffic.source} row={row} onOpen={onOpen} />
            ) : (
              <NotesView
                key={row.id}
                source={traffic.source}
                row={row}
                revision={revision}
                history={history}
              />
            )}
          </div>
        </>
      )}
    </section>
  )
}

function Messages({ traffic, row }: { traffic: Traffic; row: TrafficRow }) {
  const { source, options, setOptions } = traffic
  const { id } = row
  const [shown, setShown] = React.useState("response")
  const [changed, setChanged] = React.useState<{
    request: "request" | "sent"
    response: "response" | "delivered"
  }>({ request: "request", response: "response" })
  // The response of a running exchange arrives later, and then the messages are read again.
  const { value, error, retry } = useLoaded(
    `${id} ${row.status ?? ""} ${row.response_size ?? ""}`,
    (signal) => source.get(id, signal)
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
  const versions = {
    request: value.sent ? changed.request : "request",
    response: value.delivered ? changed.response : "response",
  } as const
  const isStacked = options.isStacked
  const min = isStacked ? 160 : 240
  const pane = (side: "request" | "response") => ({
    id: side,
    title: t(`inspector.${side}`),
    min,
    content: (
      <div className="flex size-full min-h-0 flex-col">
        {value[side === "request" ? "sent" : "delivered"] && (
          <Versions
            versions={
              side === "request"
                ? ["request", "sent"]
                : ["response", "delivered"]
            }
            shown={versions[side]}
            onChange={(version) =>
              setChanged((old) => ({ ...old, [side]: version }))
            }
          />
        )}
        <div className="min-h-0 flex-1">
          <MessagePane
            key={`${id} ${versions[side]}`}
            traffic={traffic}
            id={id}
            side={versions[side]}
            message={value[versions[side]]}
          />
        </div>
      </div>
    ),
  })
  return (
    <Split
      direction={isStacked ? "column" : "row"}
      label={t("inspector.tabs")}
      first={pane("request")}
      second={pane("response")}
      share={50}
      shown={paneOf(options.findSide) ?? shown}
      onShownChange={(side) => {
        setShown(side)
        // Find moves along, so that it never searches a message that is out of view.
        setOptions((old) =>
          old.findSide === null
            ? old
            : {
                ...old,
                findSide: versions[side === "request" ? "request" : "response"],
              }
        )
      }}
    />
  )
}

/** The pane that holds a version. */
const paneOf = (side: SideInput | null) =>
  side === "sent" ? "request" : side === "delivered" ? "response" : side

/** Chooses between the message as its author wrote it and as it went on after a change. */
function Versions({
  versions,
  shown,
  onChange,
}: {
  versions: readonly SideInput[]
  shown: SideInput
  onChange: (version: SideInput) => void
}) {
  return (
    <ToggleGroup
      type="single"
      size="sm"
      value={shown}
      aria-label={c("version.label")}
      className="shrink-0 border-b p-1"
      onValueChange={(value) => {
        const next = versions.find((known) => known === value)
        if (next) onChange(next)
      }}
    >
      {versions.map((version) => (
        <ToggleGroupItem key={version} value={version}>
          {c(`version.${version}`)}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
