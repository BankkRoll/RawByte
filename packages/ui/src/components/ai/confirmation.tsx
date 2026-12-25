import * as React from "react"
import {
  ArrowDownIcon,
  ShieldCheckIcon,
  ShieldWarningIcon,
  WarningIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"

import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useDeliberatePress } from "@rawbyte/ui/hooks/use-deliberate-press"

/** One answer. */
export type ConfirmationAction = {
  id: string
  label: string
  variant: React.ComponentProps<typeof Button>["variant"]
  onPress: () => void
  /** Whether it is out of reach for now, while others still work. */
  isOff?: boolean
  /** Whether it works only after the text was read to its end. The pledge then ends the text. */
  needsEnd?: boolean
  /** Whether it has the focus when the confirmation appears. */
  hasFocus?: boolean
}

/**
 * Asks a person to allow something.
 *
 * SECURITY: everything passed in `heading`, `sentence`, `cautions`, `pledge` and `actions` must come
 * from the engine. Words of the requester have no place here, because they could imitate those of
 * Rawbyte. Nothing here takes the focus unless an action asks for it, and the buttons work only after
 * they were visible and still for a moment.
 *
 * @param props.subject Names everything that is confirmed. A change makes the buttons settle again.
 * @param props.cautions What to notice first. It comes before everything that may need scrolling.
 * @param props.pledge What the person states by allowing it.
 * @param props.moreBelow Says that the text goes on below what is visible.
 * @param props.position Such as "1 of 3" when more are waiting.
 */
export function Confirmation({
  heading,
  position,
  sentence,
  isHighRisk,
  facts,
  subject,
  cautions = [],
  pledge,
  moreBelow,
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
  subject: string
  cautions?: readonly string[]
  pledge?: string | undefined
  moreBelow: string
  actions: readonly ConfirmationAction[]
  isBusy: boolean
  /** Stands between the text and the buttons, such as the message of a refusal. */
  children?: React.ReactNode
  className?: string
  ref?: React.Ref<HTMLElement>
}) {
  const titleId = React.useId()
  const pledgeId = React.useId()
  const moreId = React.useId()
  const { row, isReady, press } = useDeliberatePress<HTMLDivElement>(subject)
  const body = React.useRef<HTMLDivElement>(null)
  const more = React.useRef<HTMLButtonElement>(null)
  const [hasMore, setHasMore] = React.useState(false)
  const [canScroll, setCanScroll] = React.useState(false)
  const [readFor, setReadFor] = React.useState<string | null>(null)
  const measure = () => {
    if (!body.current) return
    const { scrollHeight, scrollTop, clientHeight } = body.current
    const isAtEnd = scrollHeight - scrollTop - clientHeight <= 8
    // The button is about to go away, and the focus must not go with it.
    if (isAtEnd && document.activeElement === more.current) body.current.focus()
    setHasMore(!isAtEnd)
    setCanScroll(scrollHeight - clientHeight > 8)
    if (isAtEnd && clientHeight > 0) setReadFor(subject)
  }
  const onResize = React.useEffectEvent(() => {
    // SECURITY: text that grew has a part that nobody saw.
    setReadFor(null)
    measure()
  })
  React.useEffect(() => {
    if (!body.current) return
    body.current.scrollTop = 0
    const observer = new ResizeObserver(onResize)
    observer.observe(body.current)
    for (const child of body.current.children) observer.observe(child)
    return () => observer.disconnect()
  }, [subject])
  const Icon = isHighRisk ? ShieldWarningIcon : ShieldCheckIcon
  const works = isReady && !isBusy
  const isRead = readFor === subject
  const isPledgeInText = actions.some(({ needsEnd }) => needsEnd)
  const pledgeText = pledge !== undefined && (
    <p
      id={pledgeId}
      className={cn(
        "wrap-anywhere text-muted-foreground",
        !isPledgeInText && "shrink-0 border-t px-3 py-1.5"
      )}
    >
      <Words text={pledge} />
    </p>
  )

  return (
    <section
      ref={ref}
      tabIndex={-1}
      data-slot="confirmation"
      data-ready={works || undefined}
      aria-labelledby={titleId}
      className={cn(
        "@container/confirmation flex min-h-0 w-full min-w-0 flex-col border-y-2 border-foreground bg-background text-xs/5 outline-none",
        // In a low window the place around it scrolls. Otherwise the answers would be cut off.
        "[@media(max-height:50rem)]:min-h-68",
        className
      )}
    >
      <header className="flex min-h-7 shrink-0 items-center gap-2 bg-foreground px-3 py-0.5 text-2xs font-medium text-background">
        <Icon aria-hidden="true" className="size-3.5 shrink-0" />
        <span className="min-w-0 flex-1 wrap-anywhere">
          <Words text={heading} />
        </span>
        {position !== undefined && (
          <span className="tabular-nums">{position}</span>
        )}
      </header>
      <div
        ref={body}
        tabIndex={canScroll ? 0 : undefined}
        // SECURITY: without scroll anchoring, text that grows above the end counts as unread, too.
        className="flex min-h-16 grow flex-col gap-3 overflow-y-auto px-3 py-2 outline-none [overflow-anchor:none] focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onScroll={measure}
      >
        <h3 id={titleId} className="text-sm font-medium wrap-anywhere">
          <Words text={sentence} />
        </h3>
        {cautions.length > 0 && (
          <ul data-slot="confirmation-cautions" className="flex flex-col gap-1">
            {cautions.map((caution) => (
              <li key={caution} className="flex min-w-0 items-start gap-2">
                <WarningIcon
                  aria-hidden="true"
                  className="mt-0.75 size-3.5 shrink-0 text-warning"
                />
                <span className="min-w-0 wrap-anywhere">
                  <Words text={caution} />
                </span>
              </li>
            ))}
          </ul>
        )}
        {facts}
        {isPledgeInText && pledgeText}
      </div>
      {hasMore && (
        <Button
          ref={more}
          id={moreId}
          variant="ghost"
          size="sm"
          className="w-full shrink-0 border-t border-t-border"
          onClick={() =>
            body.current?.scrollBy({ top: body.current.clientHeight * 0.8 })
          }
        >
          <ArrowDownIcon />
          {moreBelow}
        </Button>
      )}
      {children}
      {!isPledgeInText && pledgeText}
      <div
        ref={row}
        className="flex shrink-0 flex-wrap justify-end gap-2 border-t px-3 py-2 *:grow @min-[420px]/confirmation:*:grow-0"
      >
        {actions.map(
          ({ id, label, variant, onPress, isOff, needsEnd, hasFocus }) => {
            const isBlocked = isOff === true || (needsEnd === true && !isRead)
            return (
              <Button
                key={id}
                variant={variant}
                autoFocus={hasFocus}
                aria-disabled={!works || isBlocked || undefined}
                aria-describedby={
                  [
                    pledge !== undefined && pledgeId,
                    needsEnd && hasMore && moreId,
                  ]
                    .filter(Boolean)
                    .join(" ") || undefined
                }
                className="h-auto min-h-(--control-height) whitespace-normal"
                {...press(() => {
                  if (!isBusy && !isBlocked) onPress()
                })}
              >
                {label}
              </Button>
            )
          }
        )}
      </div>
    </section>
  )
}

/** Fixed words in full. A hidden character in them stands out like in any other text. */
function Words({ text }: { text: string }) {
  return <UntrustedText text={text} limit={Infinity} />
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
          <dt className="text-muted-foreground">
            <Words text={label} />
          </dt>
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
    /** What the new value opens. It is marked as a warning. */
    meaning?: React.ReactNode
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
        {lines.map(({ label, before, after, meaning }, index) => (
          <tr key={index} className="border-b align-top last:border-b-0">
            <th
              scope="row"
              className="px-2 py-1 font-normal text-muted-foreground"
            >
              <Words text={label} />
            </th>
            <td className="px-2 py-1 wrap-anywhere">
              {before ?? (
                <span className="text-muted-foreground">{names.none}</span>
              )}
            </td>
            <td className="px-2 py-1 wrap-anywhere">
              {after ?? (
                <span className="text-muted-foreground">{names.none}</span>
              )}
              {meaning !== undefined && (
                <p className="flex min-w-0 items-start gap-1.5 text-warning">
                  <WarningIcon
                    aria-hidden="true"
                    className="mt-0.75 size-3.5 shrink-0"
                  />
                  <span className="min-w-0">{meaning}</span>
                </p>
              )}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}
