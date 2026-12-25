/**
 * One component for each state that every screen must handle.
 *
 * They hold the wording and the order of the actions, so a state looks and reads the same wherever
 * it appears. Data comes in as values that are already safe to display.
 */
import * as React from "react"
import {
  ArchiveIcon,
  CloudSlashIcon,
  DatabaseIcon,
  FunnelXIcon,
  HandPalmIcon,
  HardDrivesIcon,
  HourglassMediumIcon,
  type Icon,
  ProhibitIcon,
  RobotIcon,
  ShieldWarningIcon,
  WarningOctagonIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@rawbyte/ui/components/empty"
import { Progress } from "@rawbyte/ui/components/progress"
import { Skeleton } from "@rawbyte/ui/components/skeleton"
import { Spinner } from "@rawbyte/ui/components/spinner"
import { cn } from "cn"

import { t } from "@/messages"

type Tone = "neutral" | "info" | "warning" | "error"

const TONES: Readonly<Record<Tone, string>> = {
  neutral: "text-muted-foreground",
  info: "text-info",
  warning: "text-warning",
  error: "text-destructive",
}

/** The shared shape: what happened, the facts, and what can be done now. */
function StateFrame({
  icon: StateIcon,
  tone = "neutral",
  title,
  description,
  facts = [],
  children,
  actions,
  isUrgent = false,
}: {
  icon?: Icon
  tone?: Tone
  title: string
  description?: React.ReactNode
  facts?: readonly { name: string; value: string }[]
  children?: React.ReactNode
  actions?: React.ReactNode
  /** Announces the state at once instead of when the reader is idle. */
  isUrgent?: boolean
}) {
  return (
    <Empty
      role={isUrgent ? "alert" : "status"}
      className="size-full justify-center-safe overflow-auto p-(--pane-padding)"
    >
      <EmptyHeader>
        {StateIcon && (
          <EmptyMedia className={cn("mb-1", TONES[tone])}>
            <StateIcon className="size-4" />
          </EmptyMedia>
        )}
        <EmptyTitle>{title}</EmptyTitle>
        {description && <EmptyDescription>{description}</EmptyDescription>}
      </EmptyHeader>
      {facts.length > 0 && (
        <dl className="grid max-w-full grid-cols-[auto_minmax(0,1fr)] border text-left text-xs/5">
          {facts.map(({ name, value }) => (
            <React.Fragment key={name}>
              <dt className="border-b px-3 py-1 text-muted-foreground nth-last-2:border-b-0">
                {name}
              </dt>
              <dd className="border-b px-3 py-1 break-all last:border-b-0">
                {value}
              </dd>
            </React.Fragment>
          ))}
        </dl>
      )}
      {children}
      {actions && (
        <EmptyContent className="max-w-none flex-row flex-wrap justify-center">
          {actions}
        </EmptyContent>
      )}
    </Empty>
  )
}

/** What belongs here, and one useful action. */
export function EmptyState({
  title = t("state.empty"),
  description,
  action,
}: {
  title?: string
  description: string
  action?: React.ReactNode
}) {
  return <StateFrame title={title} description={description} actions={action} />
}

const PROGRESS_DELAY_MS = 300

/** Keeps the layout in place, and shows progress only when loading takes longer than 300 ms. */
export function LoadingState({
  name,
  percent,
  onCancel,
}: {
  name: string
  /** From 0 to 100, when it is known. */
  percent?: number
  onCancel?: () => void
}) {
  const [isSlow, setIsSlow] = React.useState(false)
  React.useEffect(() => {
    const timer = setTimeout(() => setIsSlow(true), PROGRESS_DELAY_MS)
    return () => clearTimeout(timer)
  }, [])

  return (
    <div
      role="status"
      aria-busy="true"
      aria-label={t("state.loading", { name })}
      className="flex size-full flex-col gap-3 overflow-hidden p-(--pane-padding)"
    >
      <div className="flex h-(--control-height) items-center gap-2 text-xs text-muted-foreground">
        {isSlow && (
          <>
            <Spinner aria-hidden="true" className="size-3.5" />
            <span className="flex-1 truncate">
              {t("state.loading", { name })}
            </span>
            {percent !== undefined && (
              <span className="tabular-nums">
                {t("state.loadingProgress", { percent })}
              </span>
            )}
            {onCancel && (
              <Button variant="outline" onClick={onCancel}>
                {t("state.cancel")}
              </Button>
            )}
          </>
        )}
      </div>
      <div className="h-1">
        {isSlow && percent !== undefined && (
          <Progress value={percent} aria-label={t("state.loading", { name })} />
        )}
      </div>
      <div aria-hidden="true" className="flex flex-col gap-2">
        {["w-full", "w-11/12", "w-4/5", "w-full", "w-2/3"].map(
          (width, index) => (
            <Skeleton key={index} className={cn("h-4", width)} />
          )
        )}
      </div>
    </div>
  )
}

/** A line above results that are still arriving. It never covers them. */
export function PartialState({
  pending,
  onCancel,
}: {
  /** What is still running, by name. */
  pending: string
  onCancel?: () => void
}) {
  return (
    <div
      role="status"
      className="flex min-h-9 items-center gap-2 border-b bg-card px-(--pane-padding) text-xs text-muted-foreground"
    >
      <Spinner aria-hidden="true" className="size-3.5 shrink-0" />
      <span className="flex-1">{t("state.partial", { pending })}</span>
      {onCancel && (
        <Button variant="outline" size="sm" onClick={onCancel}>
          {t("state.cancel")}
        </Button>
      )}
    </div>
  )
}

/** Filters that hide everything. */
export function NoMatchState({
  filters,
  onClear,
}: {
  filters: string
  onClear: () => void
}) {
  return (
    <StateFrame
      icon={FunnelXIcon}
      title={t("state.noMatchTitle")}
      description={t("state.noMatchDescription", { filters })}
      actions={
        <Button variant="outline" onClick={onClear}>
          {t("state.clearFilters")}
        </Button>
      }
    />
  )
}

/** A failure: what failed, whether data is safe, and the next action. */
export function ErrorState({
  title,
  reason,
  code,
  isDataSafe,
  onRetry,
}: {
  title: string
  reason: string
  code: string
  isDataSafe: boolean
  /** Leave out when trying again is not safe. */
  onRetry?: () => void
}) {
  const safety = isDataSafe ? "state.errorDataSafe" : "state.errorDataAtRisk"
  return (
    <StateFrame
      isUrgent
      icon={WarningOctagonIcon}
      tone="error"
      title={title}
      description={`${reason} ${t(safety)}`}
      facts={[{ name: t("state.errorCode"), value: code }]}
      actions={
        onRetry && (
          <Button variant="outline" onClick={onRetry}>
            {t("state.retry")}
          </Button>
        )
      }
    />
  )
}

/** No outside network. Local work goes on. */
export function OfflineState({ services }: { services: string }) {
  return (
    <StateFrame
      icon={CloudSlashIcon}
      tone="warning"
      title={t("state.offlineTitle")}
      description={t("state.offlineDescription", { services })}
    />
  )
}

/** The gate refused a target. Nothing was sent. */
export function ScopeBlockedState({
  target,
  rule,
  onEditScope,
}: {
  target: string
  /** The rule that blocked it, or null when no include rule matched. */
  rule: string | null
  onEditScope: () => void
}) {
  return (
    <StateFrame
      isUrgent
      icon={ProhibitIcon}
      tone="warning"
      title={t("state.scopeTitle")}
      description={t("state.scopeDescription", { target })}
      facts={[
        { name: t("state.scopeRule"), value: rule ?? t("state.scopeNoRule") },
      ]}
      actions={
        <Button variant="outline" onClick={onEditScope}>
          {t("state.editScope")}
        </Button>
      }
    />
  )
}

/** An exact action that waits for a person. No choice is preselected. */
export function ApprovalState({
  action,
  target,
  identity,
  risk,
  expires,
  onApproveOnce,
  onApproveRun,
  onDeny,
}: {
  action: string
  target: string
  identity: string
  risk: string
  expires: string
  onApproveOnce: () => void
  onApproveRun: () => void
  onDeny: () => void
}) {
  return (
    <StateFrame
      isUrgent
      icon={HandPalmIcon}
      tone="info"
      title={t("state.approvalTitle")}
      facts={[
        { name: t("state.approvalAction"), value: action },
        { name: t("state.approvalTarget"), value: target },
        { name: t("state.approvalIdentity"), value: identity },
        { name: t("state.approvalRisk"), value: risk },
        { name: t("state.approvalExpires"), value: expires },
      ]}
      actions={
        <>
          <Button variant="outline" onClick={onDeny}>
            {t("state.deny")}
          </Button>
          <Button variant="outline" onClick={onApproveOnce}>
            {t("state.approveOnce")}
          </Button>
          <Button variant="outline" onClick={onApproveRun}>
            {t("state.approveRun")}
          </Button>
        </>
      }
    />
  )
}

/** The model declined. Its message is shown as text and never as instructions. */
export function ModelRefusalState({
  provider,
  message,
  onStop,
  onChooseModel,
}: {
  provider: string
  message: string
  onStop: () => void
  onChooseModel: () => void
}) {
  return (
    <StateFrame
      icon={RobotIcon}
      tone="warning"
      title={t("state.refusalTitle")}
      description={t("state.refusalFrom", { provider })}
      actions={
        <>
          <Button variant="outline" onClick={onStop}>
            {t("state.stopRun")}
          </Button>
          <Button variant="outline" onClick={onChooseModel}>
            {t("state.chooseModel")}
          </Button>
        </>
      }
    >
      <blockquote className="max-w-lg border-l-2 border-warning px-3 text-left text-xs/5 wrap-anywhere">
        {message}
      </blockquote>
    </StateFrame>
  )
}

/** Requests wait because of a limit. */
export function RateLimitedState({
  seconds,
  reason,
  onCancel,
  onChangeLimits,
}: {
  seconds: number
  reason: string
  onCancel: () => void
  onChangeLimits: () => void
}) {
  return (
    <StateFrame
      icon={HourglassMediumIcon}
      tone="warning"
      title={t("state.rateTitle")}
      description={t("state.rateDescription", { seconds, reason })}
      actions={
        <>
          <Button variant="outline" onClick={onCancel}>
            {t("state.cancel")}
          </Button>
          <Button variant="outline" onClick={onChangeLimits}>
            {t("state.changeLimits")}
          </Button>
        </>
      }
    />
  )
}

/** The disk is nearly full. Says whether capture still runs. */
export function LowStorageState({
  isCapturing,
  space,
  onCleanUp,
}: {
  isCapturing: boolean
  space: string
  onCleanUp: () => void
}) {
  return (
    <StateFrame
      isUrgent
      icon={HardDrivesIcon}
      tone={isCapturing ? "warning" : "error"}
      title={t("state.storageTitle")}
      description={t(
        isCapturing ? "state.storageCapturing" : "state.storagePaused",
        { space }
      )}
      actions={
        <Button variant="outline" onClick={onCleanUp}>
          {t("state.cleanUp")}
        </Button>
      }
    />
  )
}

/** A body too large to show at once. */
export function LargeBodyState({
  shown,
  total,
  preview,
  onLoadMore,
}: {
  shown: string
  total: string
  preview: string
  onLoadMore: () => void
}) {
  return (
    <StateFrame
      icon={DatabaseIcon}
      title={t("state.largeTitle")}
      description={t("state.largeDescription", { shown, total })}
      actions={
        <Button variant="outline" onClick={onLoadMore}>
          {t("state.loadMore")}
        </Button>
      }
    >
      <RawPreview text={preview} label={t("state.largeTitle")} />
    </StateFrame>
  )
}

/** Hostile or broken content. It is only ever shown as inert text. */
export function HostileContentState({
  disabled,
  preview,
  onShowRaw,
}: {
  /** What the preview turned off, by name. */
  disabled: string
  preview: string
  onShowRaw: () => void
}) {
  return (
    <StateFrame
      icon={ShieldWarningIcon}
      tone="warning"
      title={t("state.hostileTitle")}
      description={t("state.hostileDescription", { disabled })}
      actions={
        <Button variant="outline" onClick={onShowRaw}>
          {t("state.showRaw")}
        </Button>
      }
    >
      <RawPreview text={preview} label={t("state.hostileTitle")} />
    </StateFrame>
  )
}

/** Something that was deleted or moved. */
export function RemovedState({
  reason,
  onRestore,
}: {
  reason: string
  /** Leave out when it cannot be recovered. */
  onRestore?: () => void
}) {
  return (
    <StateFrame
      icon={ArchiveIcon}
      title={t("state.removedTitle")}
      description={reason}
      actions={
        onRestore && (
          <Button variant="outline" onClick={onRestore}>
            {t("state.restore")}
          </Button>
        )
      }
    />
  )
}

function RawPreview({ text, label }: { text: string; label: string }) {
  return (
    <pre
      dir="ltr"
      tabIndex={0}
      aria-label={label}
      className="max-h-32 w-full max-w-lg shrink-0 overflow-auto border bg-card p-2 text-left text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {text}
    </pre>
  )
}
