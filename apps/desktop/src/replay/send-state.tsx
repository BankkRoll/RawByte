/** What happens to a send: the question, the progress, and why nothing was sent. */
import { ProhibitIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Spinner } from "@rawbyte/ui/components/spinner"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { ApprovalView } from "@/approval/approval-view"
import type { ApprovalSource, OpenApproval } from "@/approval/source"
import { t } from "@/messages"
import { r } from "@/messages/replay"
import { formatSize } from "@/traffic/formats"

import type { Sent } from "./source"
import type { Refusal } from "./tab-work"

const REFUSALS = {
  scope: "send.refusedScope",
  variable: "send.refusedVariable",
  declined: "send.refusedDeclined",
  limit: "send.refusedLimit",
  message: "send.refusedMessage",
  failed: "send.refusedFailed",
} as const

/** Asks for a send in the place where it was started. */
export function SendQuestion({
  approval,
  source,
}: {
  approval: OpenApproval
  source: ApprovalSource
}) {
  return (
    <div className="max-h-[70%] shrink-0 overflow-y-auto border-b">
      <ApprovalView
        key={approval.id}
        approval={approval}
        source={source}
        hasFocus
      />
    </div>
  )
}

/** How far a send is, with the way to stop it. */
export function SendProgress({
  sent,
  received,
  url,
  isCancelling,
  onCancel,
}: {
  sent: Sent | null
  received: number
  url: string | null
  isCancelling: boolean
  onCancel: () => void
}) {
  return (
    <div
      role="status"
      data-testid="send-progress"
      className="flex shrink-0 flex-wrap items-center gap-2 border-b bg-card px-2 py-1 text-2xs/4"
    >
      <Spinner aria-hidden="true" className="size-3 shrink-0" />
      <span className="min-w-0 flex-1 wrap-anywhere tabular-nums">
        {isCancelling
          ? r("send.cancelling")
          : sent === null
            ? r("send.waiting")
            : r("send.progress", {
                sent: formatSize(sent.at_most),
                total: formatSize(sent.total),
                received: formatSize(received),
              })}
        {url !== null && (
          <span className="block text-muted-foreground">
            {r("send.to", { url: inert(url, 300) })}
          </span>
        )}
      </span>
      <Button
        variant="outline"
        size="xs"
        disabled={isCancelling}
        onClick={onCancel}
      >
        {t("state.cancel")}
      </Button>
    </div>
  )
}

/** Why nothing was sent. The request stays as it is. */
export function SendRefusal({ refusal }: { refusal: Refusal }) {
  return (
    <div
      role="alert"
      data-refusal={refusal.kind}
      className="flex shrink-0 items-start gap-2 border-b bg-card px-2 py-1 text-xs/5"
    >
      <ProhibitIcon
        aria-hidden="true"
        className="mt-1 size-3 shrink-0 text-destructive"
      />
      <span className="min-w-0 wrap-anywhere">
        <span className="text-destructive">{r(REFUSALS[refusal.kind])}</span>{" "}
        <UntrustedText text={refusal.reason} limit={500} />
      </span>
    </div>
  )
}
