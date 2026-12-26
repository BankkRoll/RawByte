import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { COMPARED_BYTES } from "@/comparison/bytes"
import {
  type ComparedValue,
  ValueComparison,
} from "@/comparison/value-comparison"
import { t } from "@/messages"
import { ErrorState, LoadingState } from "@/states/screen-states"

import { type Comparison, compareExchanges, type Difference } from "../compare"
import { formatCount, formatSize } from "../formats"
import { storedDocument } from "../message-document"
import type { MessageSide, TrafficRow, TrafficSource } from "../source"
import { useLoaded } from "../use-loaded"

const VIEWS = ["overview", "requestBody", "responseBody"] as const

/** Reads a body without its compression, so that its content is what is compared. */
function bodyValue(
  source: TrafficSource,
  { id }: TrafficRow,
  side: MessageSide,
  name: string
): ComparedValue {
  return {
    name,
    read: async (length, signal) => {
      const message = (await source.get(id, signal))[side]
      return message === null
        ? { bytes: new Uint8Array(), hasMore: false }
        : storedDocument(source, id, side, message, true).readBody(
            0,
            length,
            signal
          )
    },
  }
}

/** Shows what differs between two exchanges: a list of all differences, and each body in detail. */
export function CompareDialog({
  source,
  first,
  second,
  onClose,
}: {
  source: TrafficSource
  first: TrafficRow
  second: TrafficRow
  onClose: () => void
}) {
  const panelId = React.useId()
  const [view, setView] = React.useState<(typeof VIEWS)[number]>("overview")
  const side = view === "requestBody" ? "request" : "response"
  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="sm:max-w-5xl">
        <DialogHeader>
          <DialogTitle>{t("compare.title")}</DialogTitle>
          <DialogDescription>{t("compare.description")}</DialogDescription>
        </DialogHeader>
        <Tabs
          value={view}
          onValueChange={(value) => {
            const next = VIEWS.find((known) => known === value)
            if (next) setView(next)
          }}
        >
          <TabsList aria-label={t("compare.views")}>
            {VIEWS.map((known) => (
              <TabsTrigger key={known} value={known} aria-controls={panelId}>
                {t(`compare.${known}`)}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <div
          id={panelId}
          role="tabpanel"
          aria-label={t(`compare.${view}`)}
          className="h-[min(28rem,50dvh)] min-w-0 border"
        >
          {view === "overview" ? (
            <Overview source={source} first={first} second={second} />
          ) : (
            <ValueComparison
              key={view}
              id={`${first.id} ${second.id} ${view}`}
              first={bodyValue(source, first, side, t("compare.first"))}
              second={bodyValue(source, second, side, t("compare.second"))}
            />
          )}
        </div>
        <DialogFooter>
          <Button onClick={onClose}>{t("compare.close")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Overview({
  source,
  first,
  second,
}: {
  source: TrafficSource
  first: TrafficRow
  second: TrafficRow
}) {
  const { value, error, retry } = useLoaded(
    `${first.id} ${second.id}`,
    (signal) => compareExchanges(source, first, second, signal)
  )
  if (error !== null) {
    return (
      <ErrorState
        title={t("inspector.failedTitle")}
        reason={error}
        code="traffic.compare"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!value) return <LoadingState name={t("traffic.requests")} />
  return (
    <div className="size-full overflow-auto" tabIndex={0}>
      <Differences comparison={value} />
    </div>
  )
}

function nameOf(difference: Difference): string {
  const { part } = difference
  if (part === "body") {
    return t(
      difference.side === "request"
        ? "compare.requestBody"
        : "compare.responseBody"
    )
  }
  if (part === "header") {
    return t(
      difference.side === "request"
        ? "compare.requestHeader"
        : "compare.responseHeader",
      { name: inert(difference.name, 100) }
    )
  }
  return t(`column.${part}`)
}

function Differences({ comparison }: { comparison: Comparison }) {
  const { differences, isPartial } = comparison
  return (
    <>
      {differences.length === 0 ? (
        <p className="p-2">{t("compare.same")}</p>
      ) : (
        <table className="w-full min-w-120 table-fixed text-left">
          <thead>
            <tr className="border-b text-2xs text-muted-foreground">
              {(["part", "first", "second"] as const).map((name) => (
                <th key={name} scope="col" className="px-2 py-1 font-medium">
                  {t(`compare.${name}`)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {differences.slice(0, 1_000).map((difference, index) => (
              <tr key={index} className="border-b align-top last:border-b-0">
                <th scope="row" className="px-2 py-1 font-normal wrap-anywhere">
                  {nameOf(difference)}
                </th>
                {([0, 1] as const).map((place) => (
                  <td key={place} className="px-2 py-1 wrap-anywhere">
                    <Value difference={difference} place={place} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {isPartial && (
        <p className="p-2 text-warning">
          {t("compare.partial", { size: formatSize(COMPARED_BYTES) })}
        </p>
      )}
    </>
  )
}

function Value({
  difference,
  place,
}: {
  difference: Difference
  place: 0 | 1
}) {
  if (difference.part === "body") {
    const size = formatSize(difference.sizes[place])
    return difference.offset === null
      ? size
      : t("compare.differentBytes", {
          size,
          offset: formatCount(difference.offset),
        })
  }
  const value = difference.values[place]
  return value === null ? (
    <span className="text-muted-foreground">{t("compare.missing")}</span>
  ) : (
    <UntrustedText text={value} limit={500} />
  )
}
