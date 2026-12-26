import * as React from "react"
import {
  ArrowDownIcon,
  ArrowUpIcon,
  CheckCircleIcon,
  ProhibitIcon,
  QuestionIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Checkbox } from "@rawbyte/ui/components/checkbox"
import { Label } from "@rawbyte/ui/components/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { Spinner } from "@rawbyte/ui/components/spinner"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { CommandButton } from "@/actions/command-button"
import { r } from "@/messages/replay"
import { ErrorState } from "@/states/screen-states"
import { Method } from "@/traffic/cells"
import { formatCount } from "@/traffic/formats"

import { resultText, tabName } from "./names"
import { useReplayState } from "./replay-context"
import { SendProgress, SendQuestion, SendRefusal } from "./send-state"
import type { GroupCheck, GroupId, GroupResult, Tab, TabId } from "./source"
import { type GroupState, type ReplayStore, tabsOf } from "./store"

const VERDICTS = {
  allowed: { icon: CheckCircleIcon, color: "text-success" },
  asks: { icon: QuestionIcon, color: "text-warning" },
  blocked: { icon: ProhibitIcon, color: "text-destructive" },
} as const

/** Says why a group cannot be sent now. */
export function groupProblem(
  plan: GroupState,
  tabs: readonly Tab[]
): string | undefined {
  if (plan.run) return r("group.running")
  if (plan.tabs.length === 0) return r("group.none")
  if (plan.checkError !== null) return r("group.failed")
  if (!plan.check) return r("group.checking")
  for (const { tab: id, decision, missing } of plan.check.items) {
    const tab = tabs.find((one) => one.id === id)
    const name = tab ? tabName(tab) : id
    if (decision.verdict === "blocked") return r("group.blocked", { name })
    if (missing.length > 0) {
      return r("group.missing", { name, names: inert(missing.join(", "), 200) })
    }
  }
  return undefined
}

/** What sending a group does: which requests, in which order, how many, and what the gate says. */
export function GroupPane({
  store,
  id,
  onOpenResult,
}: {
  store: ReplayStore
  id: GroupId
  onOpenResult: (tab: TabId) => void
}) {
  const { groups, tabs, plans } = useReplayState(store)
  const orderId = React.useId()
  const listRef = React.useRef<HTMLOListElement>(null)
  const group = groups.find((one) => one.id === id)
  const plan = plans.get(id)
  if (!group || !plan) return null

  const { check, checkError, run, refusal, results, order } = plan
  const isRunning = run !== null
  const chosen = plan.tabs.flatMap(
    (tab) => tabs.find((one) => one.id === tab) ?? []
  )
  const left = tabsOf(tabs, id).filter((tab) => !plan.tabs.includes(tab.id))
  const move = (tab: TabId, step: -1 | 1) => {
    const next = [...plan.tabs]
    const at = next.indexOf(tab)
    const other = next[at + step]
    if (other === undefined) return
    next[at] = other
    next[at + step] = tab
    store.planGroup(id, { tabs: next })
    requestAnimationFrame(() => {
      const item = listRef.current?.querySelector(`[data-tab="${tab}"]`)
      const buttons = item?.querySelectorAll<HTMLElement>("[data-step]") ?? []
      // At the end of the list the used button is off, and the other one takes the focus.
      const enabled = [...buttons].filter((one) => !one.matches(":disabled"))
      const same = enabled.find((one) => one.dataset.step === String(step))
      ;(same ?? enabled[0])?.focus()
    })
  }

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b px-2 py-1">
        <h3 className="min-w-0 flex-1 truncate font-medium">
          {r("group.title", { name: inert(group.name, 100) })}
        </h3>
        <CommandButton
          action={isRunning ? "replay.cancel" : "replay.groupSend"}
        />
      </div>
      {run?.approval ? (
        <SendQuestion approval={run.approval} source={store.source.approvals} />
      ) : (
        run && (
          <SendProgress
            {...run}
            received={0}
            url={null}
            onCancel={() => store.cancelGroup(id)}
          />
        )
      )}
      {refusal && <SendRefusal refusal={refusal} />}
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b px-2 py-1">
        <Label htmlFor={orderId} className="text-2xs text-muted-foreground">
          {r("group.order")}
        </Label>
        <Select
          value={order}
          disabled={isRunning}
          onValueChange={(value) => {
            const next = store.source.limits.orders.find(
              (known) => known === value
            )
            if (next) store.planGroup(id, { order: next })
          }}
        >
          <SelectTrigger id={orderId} size="sm">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {store.source.limits.orders.map((known) => (
              <SelectItem key={known} value={known}>
                {r(`group.${known}`)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <span className="min-w-40 flex-1 text-2xs text-muted-foreground">
          {r(`group.${order}Text`)}
        </span>
      </div>
      <Count check={check} hasNone={chosen.length === 0} />
      {checkError !== null && (
        <ErrorState
          title={r("group.failed")}
          reason={inert(checkError)}
          code="replay.group.check"
          isDataSafe
          onRetry={() => void store.checkGroup(id)}
        />
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        <ol ref={listRef} aria-label={r("group.list")}>
          {chosen.map((tab, index) => (
            <Item
              key={tab.id}
              tab={tab}
              place={index + 1}
              isFirst={index === 0}
              isLast={index === chosen.length - 1}
              isRunning={isRunning}
              item={check?.items.find((one) => one.tab === tab.id) ?? null}
              result={results.get(tab.id) ?? null}
              onInclude={() =>
                store.planGroup(id, {
                  tabs: plan.tabs.filter((one) => one !== tab.id),
                })
              }
              onMove={(step) => move(tab.id, step)}
              onOpenResult={() => onOpenResult(tab.id)}
            />
          ))}
        </ol>
        {left.length > 0 && (
          <ul>
            {left.map((tab) => (
              <li
                key={tab.id}
                className="flex min-h-9 items-center gap-2 border-b px-2 text-muted-foreground"
              >
                <Include
                  tab={tab}
                  isIncluded={false}
                  isRunning={isRunning}
                  onChange={() =>
                    store.planGroup(id, { tabs: [...plan.tabs, tab.id] })
                  }
                />
                <TabText tab={tab} />
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}

function Count({
  check,
  hasNone,
}: {
  check: GroupCheck | null
  hasNone: boolean
}) {
  const text = hasNone
    ? r("group.none")
    : !check
      ? r("group.checking")
      : `${
          check.most_requests > check.requests
            ? r("group.requestsMost", {
                count: formatCount(check.requests),
                most: formatCount(check.most_requests),
              })
            : r("group.requests", { count: formatCount(check.requests) })
        } ${r("group.counts")}`
  return (
    <p
      role="status"
      data-testid="group-count"
      className="shrink-0 border-b bg-card px-2 py-1 text-xs/5"
    >
      {text}
    </p>
  )
}

function Include({
  tab,
  isIncluded,
  isRunning,
  onChange,
}: {
  tab: Tab
  isIncluded: boolean
  isRunning: boolean
  onChange: () => void
}) {
  return (
    <Checkbox
      aria-label={r("group.leaveOut", { name: tabName(tab) })}
      checked={isIncluded}
      disabled={isRunning}
      onCheckedChange={onChange}
    />
  )
}

function TabText({ tab }: { tab: Tab }) {
  return (
    <span className="flex min-w-0 flex-1 items-center gap-2">
      <span className="max-w-16 shrink-0 truncate text-2xs">
        <Method method={tab.method} />
      </span>
      <UntrustedText
        text={tab.name ?? `${tab.host}${tab.path}`}
        limit={200}
        hasTitle
        className="min-w-0 truncate"
      />
    </span>
  )
}

function Item({
  tab,
  place,
  isFirst,
  isLast,
  isRunning,
  item,
  result,
  onInclude,
  onMove,
  onOpenResult,
}: {
  tab: Tab
  place: number
  isFirst: boolean
  isLast: boolean
  isRunning: boolean
  item: GroupCheck["items"][number] | null
  result: GroupResult | null
  onInclude: () => void
  onMove: (step: -1 | 1) => void
  onOpenResult: () => void
}) {
  const name = tabName(tab)
  const verdict = item && VERDICTS[item.decision.verdict]
  const VerdictIcon = verdict?.icon
  const refused = result?.refused ?? null
  return (
    <li data-tab={tab.id} className="border-b px-2 py-1">
      <div className="flex min-h-7 items-center gap-2">
        <Include
          tab={tab}
          isIncluded
          isRunning={isRunning}
          onChange={onInclude}
        />
        <span className="shrink-0 text-2xs text-muted-foreground tabular-nums">
          {place}
        </span>
        <TabText tab={tab} />
        {result?.version ? (
          <Button
            variant="outline"
            size="xs"
            aria-label={r("group.openResult", { name })}
            onClick={onOpenResult}
          >
            {`${r("group.done", { number: result.version.number })}: ${resultText(result.version)}`}
          </Button>
        ) : (
          isRunning &&
          result === null && (
            <span className="flex shrink-0 items-center gap-1 text-2xs text-muted-foreground">
              <Spinner aria-hidden="true" className="size-3" />
              {r("group.waiting")}
            </span>
          )
        )}
        <Button
          variant="ghost"
          size="icon-sm"
          data-step="-1"
          aria-label={r("group.up", { name })}
          disabled={isFirst || isRunning}
          onClick={() => onMove(-1)}
        >
          <ArrowUpIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          data-step="1"
          aria-label={r("group.down", { name })}
          disabled={isLast || isRunning}
          onClick={() => onMove(1)}
        >
          <ArrowDownIcon />
        </Button>
      </div>
      {refused !== null && (
        <p className="pl-6 text-2xs/4 wrap-anywhere text-destructive">
          {r("group.notSent", { reason: inert(refused, 300) })}
        </p>
      )}
      {item && verdict && VerdictIcon && result === null && (
        <p
          data-verdict={item.decision.verdict}
          className="flex items-start gap-1.5 pl-6 text-2xs/4 wrap-anywhere"
        >
          <VerdictIcon
            aria-hidden="true"
            className={cn("mt-0.5 size-3 shrink-0", verdict.color)}
          />
          <span className="min-w-0">
            <span className={verdict.color}>
              {r(`gate.${item.decision.verdict}`, {
                destination: inert(item.decision.destination, 300),
              })}
            </span>{" "}
            <span className="text-muted-foreground">
              {inert(item.decision.reason, 300)}
            </span>
          </span>
        </p>
      )}
      {item && item.missing.length > 0 && (
        <p className="pl-6 text-2xs/4 wrap-anywhere text-destructive">
          {r("send.missing", { names: inert(item.missing.join(", "), 200) })}
        </p>
      )}
    </li>
  )
}
