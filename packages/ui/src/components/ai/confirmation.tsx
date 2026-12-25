import * as React from "react"
import {
  ArrowDownIcon,
  ShieldCheckIcon,
  ShieldWarningIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"

import { Button } from "@rawbyte/ui/components/button"
import { useDeliberatePress } from "@rawbyte/ui/hooks/use-deliberate-press"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"

/** One answer. */
export type ConfirmationAction = {
  id: string
  label: string
  variant: React.ComponentProps<typeof Button>["variant"]
  onPress: () => void
}

/**
 * Asks a person to allow something.
 *
 * SECURITY: everything passed in `heading`, `sentence`, `facts` and `actions` must come from the
 * engine. Words of a model, a target or an outside client belong into `statement`, which is drawn
 * apart and says who wrote it. Nothing here takes the focus, and the buttons work only after they
 * were visible and still for a moment.
 *
 * @param props.position Such as "1 of 3" when more are waiting.
 */
export function Confirmation({
  heading,
  position,
  sentence,
  isHighRisk,
  facts,
  statementTitle,
  statement,
  actions,
  isBusy,
  children,
  className,
  ref,
}: {
  heading: string
  position?: string | undefined
  sentence: string
  isHighRisk: boolean
  facts: React.ReactNode
  statementTitle: string
  statement?: React.ReactNode
  actions: readonly ConfirmationAction[]
  isBusy: boolean
  /** Stands between the text and the buttons, such as the message of a refusal. */
  children?: React.ReactNode
  className?: string
  ref?: React.Ref<HTMLElement>
}) {
  const titleId = React.useId()
  const labels = useAiLabels()
  const { row, isReady, press } = useDeliberatePress<HTMLDivElement>()
  const body = React.useRef<HTMLDivElement>(null)
  const [hasMore, setHasMore] = React.useState(false)
  const measure = () => {
    if (!body.current) return
    const { scrollHeight, scrollTop, clientHeight } = body.current
    setHasMore(scrollHeight - scrollTop - clientHeight > 8)
  }
  const onResize = React.useEffectEvent(measure)
  React.useEffect(() => {
    if (!body.current) return
    const observer = new ResizeObserver(onResize)
    observer.observe(body.current)
    for (const child of body.current.children) observer.observe(child)
    return () => observer.disconnect()
  }, [])
  const Icon = isHighRisk ? ShieldWarningIcon : ShieldCheckIcon
  const works = isReady && !isBusy

  return (
    <section
      ref={ref}
      tabIndex={-1}
      data-slot="confirmation"
      data-ready={works || undefined}
      aria-labelledby={titleId}
      className={cn(
        "flex min-h-0 min-w-0 flex-col border-y-2 border-foreground bg-background text-xs/5 outline-none",
        className
      )}
    >
      <header className="flex min-h-7 shrink-0 items-center gap-2 bg-foreground px-3 py-0.5 text-2xs font-medium text-background">
        <Icon aria-hidden="true" className="size-3.5 shrink-0" />
        <span className="min-w-0 flex-1 wrap-anywhere">{heading}</span>
        {position !== undefined && (
          <span className="tabular-nums">{position}</span>
        )}
      </header>
      <div
        ref={body}
        tabIndex={hasMore ? 0 : undefined}
        className="flex min-h-16 flex-col gap-3 overflow-y-auto px-3 py-2 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onScroll={measure}
      >
        <h3 id={titleId} className="text-sm font-medium wrap-anywhere">
          {sentence}
        </h3>
        {facts}
        {statement !== undefined && (
          <div className="border border-dashed">
            <p className="border-b border-dashed px-2 py-1 text-2xs text-muted-foreground">
              {statementTitle}
            </p>
            <div className="max-h-24 overflow-y-auto px-2 py-1 wrap-anywhere text-muted-foreground">
              {statement}
            </div>
          </div>
        )}
      </div>
      {hasMore && (
        <Button
          variant="ghost"
          size="sm"
          className="w-full shrink-0 border-t border-t-border"
          onClick={() =>
            body.current?.scrollBy({ top: body.current.clientHeight * 0.8 })
          }
        >
          <ArrowDownIcon />
          {labels.moreBelow}
        </Button>
      )}
      {children}
      <div
        ref={row}
        className="flex shrink-0 flex-wrap justify-end gap-2 border-t px-3 py-2 *:grow @min-[420px]/confirmation:*:grow-0"
      >
        {actions.map(({ id, label, variant, onPress }) => (
          <Button
            key={id}
            variant={variant}
            aria-disabled={!works || undefined}
            className="h-auto min-h-(--control-height) whitespace-normal"
            {...press(() => {
              if (!isBusy) onPress()
            })}
          >
            {label}
          </Button>
        ))}
      </div>
    </section>
  )
}

/** Labeled values, one under the other. */
export function FactList({
  facts,
}: {
  facts: readonly { label: string; value: React.ReactNode }[]
}) {
  return (
    <dl className="grid grid-cols-[minmax(4rem,auto)_minmax(0,1fr)] gap-x-4 gap-y-1">
      {facts.map(({ label, value }, index) => (
        <React.Fragment key={index}>
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="min-w-0 wrap-anywhere">{value}</dd>
        </React.Fragment>
      ))}
    </dl>
  )
}

/**
 * What changes, line by line.
 *
 * @param props.names Words for the two sides and for a side without a value.
 */
export function ChangeTable({
  names,
  lines,
}: {
  names: { what: string; before: string; after: string; none: string }
  lines: readonly {
    label: string
    before: React.ReactNode
    after: React.ReactNode
  }[]
}) {
  return (
    <table className="w-full table-fixed border-collapse border text-left">
      <thead>
        <tr className="border-b text-2xs text-muted-foreground">
          <th scope="col" className="w-1/4 px-2 py-1 font-medium">
            {names.what}
          </th>
          <th scope="col" className="px-2 py-1 font-medium">
            {names.before}
          </th>
          <th scope="col" className="px-2 py-1 font-medium">
            {names.after}
          </th>
        </tr>
      </thead>
      <tbody>
        {lines.map(({ label, before, after }, index) => (
          <tr key={index} className="border-b align-top last:border-b-0">
            <th
              scope="row"
              className="px-2 py-1 font-normal text-muted-foreground"
            >
              {label}
            </th>
            <td className="px-2 py-1 wrap-anywhere text-diff-removed">
              {before ?? (
                <span className="text-muted-foreground">{names.none}</span>
              )}
            </td>
            <td className="px-2 py-1 wrap-anywhere text-diff-added">
              {after ?? (
                <span className="text-muted-foreground">{names.none}</span>
              )}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}
