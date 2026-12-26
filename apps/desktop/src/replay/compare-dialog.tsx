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
import { XIcon } from "@phosphor-icons/react"

import { COMPARED_BYTES } from "@/comparison/bytes"
import {
  type ComparedValue,
  ValueComparison,
} from "@/comparison/value-comparison"
import { r } from "@/messages/replay"
import { ErrorState, LoadingState } from "@/states/screen-states"
import { formatCount, formatDuration, formatSize } from "@/traffic/formats"
import { storedDocument } from "@/traffic/message-document"
import type { MessageSide, TrafficSource } from "@/traffic/source"
import { useLoaded } from "@/traffic/use-loaded"

import {
  compareVersions,
  PLACE_PREFIX,
  type VersionDifference,
} from "./compare-versions"
import { answerOf } from "./names"
import type { Version } from "./source"

const VIEWS = ["overview", "response", "request"] as const

function bodyOf(
  source: TrafficSource,
  version: Version,
  side: MessageSide
): ComparedValue {
  return {
    name: r("compare.version", { number: version.number }),
    read: async (length, signal) => {
      const id = answerOf(version)?.exchange
      const message = id ? (await source.get(id, signal))[side] : null
      return id && message
        ? storedDocument(source, id, side, message, true).readBody(
            0,
            length,
            signal
          )
        : { bytes: new Uint8Array(), hasMore: false }
    },
  }
}

/** Compares two versions by status, headers, time, text, bytes and structure. */
export function CompareVersionsDialog({
  source,
  first,
  second,
  ignored,
  onIgnoredChange,
  onClose,
}: {
  source: TrafficSource
  first: Version
  second: Version
  ignored: readonly string[]
  onIgnoredChange: (ignored: string[]) => void
  onClose: () => void
}) {
  const panelId = React.useId()
  const [view, setView] = React.useState<(typeof VIEWS)[number]>("overview")
  const ignore = (key: string) =>
    onIgnoredChange([...new Set([...ignored, key])])
  const paths = new Set(
    ignored
      .filter((key) => key.startsWith(PLACE_PREFIX))
      .map((key) => key.slice(PLACE_PREFIX.length))
  )
  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="sm:max-w-5xl">
        <DialogHeader>
          <DialogTitle>{r("compare.title")}</DialogTitle>
          <DialogDescription>
            {r("compare.description", {
              first: first.number,
              second: second.number,
            })}
          </DialogDescription>
        </DialogHeader>
        <Tabs
          value={view}
          onValueChange={(value) => {
            const next = VIEWS.find((known) => known === value)
            if (next) setView(next)
          }}
        >
          <TabsList aria-label={r("compare.views")}>
            {VIEWS.map((known) => (
              <TabsTrigger key={known} value={known} aria-controls={panelId}>
                {r(`compare.${known}`)}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <div
          id={panelId}
          role="tabpanel"
          aria-label={r(`compare.${view}`)}
          className="h-[min(28rem,50dvh)] min-w-0 border"
        >
          {view === "overview" ? (
            <Overview
              source={source}
              first={first}
              second={second}
              ignored={ignored}
              onIgnore={ignore}
            />
          ) : (
            <ValueComparison
              key={view}
              id={`${first.id} ${second.id} ${view}`}
              first={bodyOf(source, first, view)}
              second={bodyOf(source, second, view)}
              ignoring={{
                paths,
                onIgnore: (path) => ignore(`${PLACE_PREFIX}${path}`),
              }}
            />
          )}
        </div>
        {ignored.length > 0 && (
          <section aria-label={r("compare.ignored")} className="min-w-0">
            <h3 className="pb-1 text-2xs text-muted-foreground">
              {r("compare.ignored")}
            </h3>
            <ul className="flex max-h-20 flex-wrap gap-1 overflow-y-auto">
              {ignored.map((key) => (
                <li key={key} className="max-w-full">
                  <Button
                    variant="outline"
                    size="xs"
                    className="max-w-full"
                    aria-label={r("compare.watch", { name: inert(key, 100) })}
                    onClick={() =>
                      onIgnoredChange(ignored.filter((one) => one !== key))
                    }
                  >
                    <UntrustedText
                      text={key}
                      limit={100}
                      className="truncate"
                    />
                    <XIcon />
                  </Button>
                </li>
              ))}
            </ul>
          </section>
        )}
        <DialogFooter>
          <Button onClick={onClose}>{r("compare.close")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Overview({
  source,
  first,
  second,
  ignored,
  onIgnore,
}: {
  source: TrafficSource
  first: Version
  second: Version
  ignored: readonly string[]
  onIgnore: (key: string) => void
}) {
  const { value, error, retry } = useLoaded(
    `${first.id} ${second.id}`,
    (signal) => compareVersions(source, first, second, signal)
  )
  if (error !== null) {
    return (
      <ErrorState
        title={r("compare.title")}
        reason={inert(error)}
        code="replay.compare"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!value) return <LoadingState name={r("versions.loading")} />
  const shown = value.differences.filter(({ key }) => !ignored.includes(key))
  return (
    <div
      role="region"
      aria-label={r("compare.overview")}
      tabIndex={0}
      className="size-full overflow-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
    >
      {shown.length === 0 ? (
        <p role="status" className="p-2">
          {r("compare.none")}
        </p>
      ) : (
        <table className="w-full min-w-120 table-fixed text-left">
          <thead>
            <tr className="border-b text-2xs text-muted-foreground">
              {[
                r("compare.part"),
                r("compare.version", { number: first.number }),
                r("compare.version", { number: second.number }),
              ].map((name, index) => (
                <th key={index} scope="col" className="px-2 py-1 font-medium">
                  {name}
                </th>
              ))}
              <th className="w-24">
                <span className="sr-only">{r("compare.ignored")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {shown.map((difference) => (
              <DifferenceRow
                key={`${difference.kind} ${difference.key}`}
                difference={difference}
                onIgnore={() => onIgnore(difference.key)}
              />
            ))}
          </tbody>
        </table>
      )}
      {value.isPartial && (
        <p className="p-2 text-warning">
          {r("compare.partial", { size: formatSize(COMPARED_BYTES) })}
        </p>
      )}
    </div>
  )
}

function DifferenceRow({
  difference,
  onIgnore,
}: {
  difference: VersionDifference
  onIgnore: () => void
}) {
  const { kind, name, values, offset } = difference
  const label = r(`compare.${kind}`, { name: inert(name, 100) })
  const shown = (value: string | number | null) => {
    if (value === null) {
      return (
        <span className="text-muted-foreground">{r("compare.missing")}</span>
      )
    }
    if (typeof value === "string") {
      return <UntrustedText text={value} limit={500} />
    }
    if (kind === "duration") return formatDuration(value)
    return offset === null
      ? formatSize(value)
      : r("compare.bodyDiffers", {
          size: formatSize(value),
          offset: formatCount(offset),
        })
  }
  return (
    <tr className="border-b align-top last:border-b-0">
      <th scope="row" className="px-2 py-1 font-normal wrap-anywhere">
        {label}
      </th>
      {values.map((value, index) => (
        <td key={index} className="px-2 py-1 wrap-anywhere">
          {shown(value)}
        </td>
      ))}
      <td className="px-1 text-right">
        <Button
          variant="ghost"
          size="xs"
          aria-label={r("compare.ignore", { name: label })}
          onClick={onIgnore}
        >
          {r("compare.ignore", { name: "" }).trim()}
        </Button>
      </td>
    </tr>
  )
}
