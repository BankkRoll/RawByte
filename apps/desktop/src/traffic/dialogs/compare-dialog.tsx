import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { t } from "@/messages"
import { ErrorState, LoadingState } from "@/states/screen-states"

import {
  COMPARED_BYTES,
  type Comparison,
  compareExchanges,
  type Difference,
} from "../compare"
import { formatCount, formatSize } from "../formats"
import type { TrafficRow, TrafficSource } from "../source"
import { useLoaded } from "../use-loaded"

/** Lists what differs between two exchanges. */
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
  const { value, error, retry } = useLoaded(
    `${first.id} ${second.id}`,
    (signal) => compareExchanges(source, first, second, signal)
  )
  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>{t("compare.title")}</DialogTitle>
          <DialogDescription>{t("compare.description")}</DialogDescription>
        </DialogHeader>
        <div className="h-80 min-w-0 overflow-auto border" tabIndex={0}>
          {error !== null ? (
            <ErrorState
              title={t("inspector.failedTitle")}
              reason={error}
              code="traffic.compare"
              isDataSafe
              onRetry={retry}
            />
          ) : value ? (
            <Differences comparison={value} />
          ) : (
            <LoadingState name={t("traffic.requests")} />
          )}
        </div>
        <DialogFooter>
          <Button onClick={onClose}>{t("compare.close")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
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
