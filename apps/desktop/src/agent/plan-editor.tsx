/**
 * A plan that waits for approval. The person can change every step and the budget first.
 *
 * SECURITY: approving sends the plan exactly as it is on screen. When the agent changes it in the
 * meantime, the screen starts again from the new one and the buttons have to settle again.
 */
import * as React from "react"
import {
  ArrowDownIcon,
  ArrowUpIcon,
  PencilSimpleIcon,
  PlusIcon,
  TrashIcon,
  XIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Plan as PlanBox } from "@rawbyte/ui/components/ai/plan"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { Tag } from "@rawbyte/ui/components/tag"
import { Textarea } from "@rawbyte/ui/components/textarea"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useDeliberatePress } from "@rawbyte/ui/hooks/use-deliberate-press"

import { a } from "@/messages/agent"
import { q } from "@/messages/approval"

import { useAgent } from "./agent-context"
import { useChat } from "./chat-context"
import { cost, readCount, whole } from "./format"
import {
  changesOf,
  type DraftStep,
  draftOf,
  finishPlan,
  MOST,
  moveStep,
  openStep,
  type PlanChanges,
  type PlanDraft,
  restoreStep,
  type StepChange,
  visibleText,
} from "./plan-draft"
import { problemText, requestsOf, requestsText, wordsOf } from "./plan-words"
import type { ConversationId, Plan } from "./source"

type StepButton = "edit" | "up" | "down"

/** The plan with its steps and budget as fields. Give it the content of the plan as its key. */
export function PlanEditor({
  id,
  plan,
  content,
}: {
  id: ConversationId
  plan: Plan
  content: string
}) {
  const { say } = useChat()
  const { draft, lost, change, forgetLost, settle } = usePlanDraft(
    id,
    plan,
    content
  )
  const [openKey, setOpenKey] = React.useState<string | null>(null)
  const list = React.useRef<HTMLOListElement>(null)
  const addButton = React.useRef<HTMLButtonElement>(null)
  // A button that goes away with its step would lose the focus. React keeps it on one that moves.
  const [focus, setFocus] = React.useState<{
    key: string | null
    button: StepButton
  } | null>(null)
  React.useEffect(() => {
    if (!focus) return
    const steps = [...(list.current?.children ?? [])]
    const step = steps.find(
      (one) => one instanceof HTMLElement && one.dataset.step === focus.key
    )
    const button = step?.querySelector<HTMLElement>(
      `[data-do="${focus.button}"]`
    )
    ;(button ?? addButton.current)?.focus()
  }, [focus])

  const { steps } = draft
  const changes = changesOf(plan, draft)
  const setSteps = (next: readonly DraftStep[]) =>
    change({ ...draft, steps: next })

  const add = () => {
    const key = `added-${crypto.randomUUID()}`
    setSteps([
      ...steps,
      { key, from: null, text: "", requests: "0", targets: "" },
    ])
    setOpenKey(key)
  }
  const move = (key: string, by: 1 | -1) => {
    const next = moveStep(steps, key, by)
    if (next === steps) return
    setSteps(next)
    const place = next.findIndex((step) => step.key === key) + 1
    say(a("plan.said.moved", { place, most: next.length }))
  }
  const remove = (key: string) => {
    const place = steps.findIndex((step) => step.key === key)
    const next = steps.toSpliced(place, 1)
    setSteps(next)
    if (openKey === key) setOpenKey(null)
    setFocus({ key: (next[place] ?? next.at(-1))?.key ?? null, button: "edit" })
    say(a("plan.said.removed", { place }))
  }

  return (
    <PlanBox
      title={<Prose text={plan.goal.untrusted_content} />}
      version={a("plan.version", { version: plan.version })}
      status={<span className="font-medium">{a("plan.waiting")}</span>}
      budget={null}
      notice={lost.length > 0 && <Lost lines={lost} onClose={forgetLost} />}
      actions={
        <Decision
          id={id}
          plan={plan}
          draft={draft}
          changes={changes}
          onChange={change}
          onSettled={settle}
          onUndo={() => {
            change(draftOf(plan))
            setOpenKey(null)
            say(a("plan.said.undone"))
          }}
        />
      }
    >
      <ol ref={list} aria-label={a("plan.steps")} className="divide-y">
        {steps.map((step, index) => (
          <li
            key={step.key}
            data-step={step.key}
            className="flex min-w-0 gap-2 px-2 py-1.5"
          >
            <span className="w-4 shrink-0 text-right text-muted-foreground tabular-nums">
              {index + 1}
            </span>
            {openKey === step.key ? (
              <StepFields
                step={step}
                place={index + 1}
                onChange={(next) => setSteps(steps.with(index, next))}
                onClose={() => {
                  setOpenKey(null)
                  setFocus({ key: step.key, button: "edit" })
                }}
              />
            ) : (
              <StepText step={step} change={changes.steps.get(step.key)} />
            )}
            <StepButtons
              place={index + 1}
              count={steps.length}
              isOpen={openKey === step.key}
              onEdit={() => {
                setSteps(steps.with(index, openStep(step)))
                setOpenKey(step.key)
              }}
              onMove={(by) => move(step.key, by)}
              onRemove={() => remove(step.key)}
            />
          </li>
        ))}
      </ol>
      <div className="px-2 py-1">
        <Button
          ref={addButton}
          variant="ghost"
          size="sm"
          aria-disabled={steps.length >= MOST.steps || undefined}
          onClick={() => {
            if (steps.length < MOST.steps) add()
          }}
        >
          <PlusIcon />
          {a("plan.add")}
        </Button>
      </div>
      {changes.removed.length > 0 && (
        <section
          aria-label={a("plan.removed")}
          className="border-t px-2 py-1 text-muted-foreground"
        >
          <h4 className="text-2xs">{a("plan.removed")}</h4>
          <ul>
            {changes.removed.map((step) => (
              <li
                key={step.id}
                className="flex min-w-0 items-start gap-2 py-0.5"
              >
                <s className="min-w-0 flex-1 wrap-anywhere">
                  <Prose text={step.text.untrusted_content} />
                </s>
                <Button
                  variant="outline"
                  size="xs"
                  onClick={() => {
                    setSteps(restoreStep(steps, step, plan.steps))
                    setFocus({ key: step.id, button: "edit" })
                    say(a("plan.said.restored"))
                  }}
                >
                  {a("plan.restore")}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}
      <StopConditions plan={plan} />
    </PlanBox>
  )
}

/** What ends the plan early. */
export function StopConditions({ plan }: { plan: Plan }) {
  if (plan.stop_when.length === 0) return null
  return (
    <div className="px-2 pt-1 text-2xs text-muted-foreground">
      <p className="font-medium">{a("plan.stopWhen")}</p>
      <ul className="list-['-__'] pl-4">
        {plan.stop_when.map((condition, index) => (
          <li key={index} className="wrap-anywhere">
            <Prose text={condition.untrusted_content} />
          </li>
        ))}
      </ul>
    </div>
  )
}

/** Reads and keeps the changes, so that they survive scrolling and show on both screens. */
function usePlanDraft(id: ConversationId, plan: Plan, content: string) {
  const drafts = useAgent()?.planDrafts
  if (!drafts) throw new Error("A plan needs the agent above it")
  const kept = React.useSyncExternalStore(drafts.subscribe, () =>
    drafts.get(id)
  )
  const original = React.useMemo(() => draftOf(plan), [plan])
  const isSame = kept?.content === content
  const draft = isSame ? kept.draft : original
  const lost = !kept
    ? []
    : isSame || kept.words.length === 0
      ? kept.lost
      : kept.words
  const keep = (next: PlanDraft, stillLost: readonly string[]) =>
    drafts.set(id, {
      content,
      draft: next,
      words: wordsOf(plan, next),
      lost: stillLost,
    })
  return {
    draft,
    lost,
    change: (next: PlanDraft) => keep(next, lost),
    forgetLost: () => keep(draft, []),
    // The draft stays on screen until the engine reports the decision. The next plan must not call
    // its changes lost.
    settle: () => drafts.set(id, { content, draft, words: [], lost: [] }),
  }
}

function Lost({
  lines,
  onClose,
}: {
  lines: readonly string[]
  onClose: () => void
}) {
  return (
    <div
      data-slot="plan-lost"
      className="flex min-w-0 items-start gap-2 border-b px-2 py-1.5"
    >
      <div className="min-w-0 flex-1">
        <p className="font-medium">{a("plan.lost")}</p>
        <ul className="list-['-__'] pl-4 text-muted-foreground">
          {lines.map((line, index) => (
            <li key={index} className="wrap-anywhere">
              <Prose text={line} />
            </li>
          ))}
        </ul>
      </div>
      <Button
        variant="ghost"
        size="icon-xs"
        aria-label={a("chat.dismiss")}
        onClick={onClose}
      >
        <XIcon />
      </Button>
    </div>
  )
}

/** How much a step may send, and where. */
export function StepFacts({
  requests,
  targets,
}: {
  requests: number | null
  targets: readonly string[]
}) {
  return (
    <span className="block text-2xs/5 text-muted-foreground">
      {requests === null ? a("plan.stepNoNumber") : requestsText(requests)}
      {targets.map((target, index) => (
        <span key={index} className="block wrap-anywhere">
          <UntrustedText text={target} limit={MOST.length} />
        </span>
      ))}
    </span>
  )
}

function StepText({
  step,
  change,
}: {
  step: DraftStep
  change: StepChange | undefined
}) {
  const { from, text, requests, targets } = step
  const isChanged =
    change && (change.hasText || change.hasRequests || change.hasTargets)
  return (
    <div className="min-w-0 flex-1">
      <p className="wrap-anywhere">
        {text.trim() === "" ? (
          <span className="text-destructive">{a("plan.stepEmpty")}</span>
        ) : (
          <Prose text={text} />
        )}
      </p>
      <StepFacts
        requests={readCount(requests, MOST.requests, 0)}
        targets={targets.split("\n").filter((line) => line.trim() !== "")}
      />
      {change && (
        <div className="mt-1 flex flex-wrap gap-1">
          {change.isAdded && <Tag tone="info">{a("plan.tag.added")}</Tag>}
          {isChanged && <Tag tone="warning">{a("plan.tag.changed")}</Tag>}
          {change.isMoved && <Tag>{a("plan.tag.moved")}</Tag>}
        </div>
      )}
      {from && isChanged && (
        <div className="mt-1 border-l-2 pl-2 text-2xs/5 text-muted-foreground">
          <span>{a("plan.was")}</span>
          {change.hasText && (
            <p className="wrap-anywhere">
              <Prose text={from.text.untrusted_content} />
            </p>
          )}
          {(change.hasRequests || change.hasTargets) && (
            <StepFacts
              requests={from.requests}
              targets={
                change.hasTargets
                  ? from.targets.map((target) => target.untrusted_content)
                  : []
              }
            />
          )}
        </div>
      )}
    </div>
  )
}

function StepFields({
  step,
  place,
  onChange,
  onClose,
}: {
  step: DraftStep
  place: number
  onChange: (step: DraftStep) => void
  onClose: () => void
}) {
  const id = React.useId()
  return (
    <div
      role="group"
      aria-label={a("plan.stepName", { place })}
      className="flex min-w-0 flex-1 flex-col gap-2"
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return
        event.stopPropagation()
        onClose()
      }}
    >
      <div className="flex flex-col gap-1">
        <label htmlFor={`${id}-text`}>{a("plan.field.text")}</label>
        <VisibleTextarea
          autoFocus
          id={`${id}-text`}
          value={step.text}
          maxLength={MOST.length}
          onValueChange={(text) => onChange({ ...step, text })}
        />
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={`${id}-targets`}>{a("plan.field.targets")}</label>
        <VisibleTextarea
          id={`${id}-targets`}
          spellCheck={false}
          value={step.targets}
          aria-describedby={`${id}-note`}
          onValueChange={(targets) => onChange({ ...step, targets })}
        />
        <p id={`${id}-note`} className="text-2xs text-muted-foreground">
          {a("plan.field.targetsNote")}
        </p>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <NumberField
          name={a("plan.field.requests")}
          value={step.requests}
          isWrong={readCount(step.requests, MOST.requests, 0) === null}
          onChange={(requests) => onChange({ ...step, requests })}
        />
        <Button variant="outline" size="sm" onClick={onClose}>
          {a("plan.done")}
        </Button>
      </div>
    </div>
  )
}

/** A field that never holds a character that cannot be seen. */
function VisibleTextarea({
  onValueChange,
  ...props
}: Omit<React.ComponentProps<typeof Textarea>, "onChange"> & {
  onValueChange: (value: string) => void
}) {
  return (
    <Textarea
      rows={2}
      className="min-h-12 resize-none text-xs/5"
      onChange={({ target, nativeEvent }) => {
        // Changing the text under an input method would break the word that is being written.
        const isComposing =
          nativeEvent instanceof InputEvent && nativeEvent.isComposing
        onValueChange(isComposing ? target.value : visibleText(target.value))
      }}
      onCompositionEnd={({ currentTarget }) =>
        onValueChange(visibleText(currentTarget.value))
      }
      {...props}
    />
  )
}

function StepButtons({
  place,
  count,
  isOpen,
  onEdit,
  onMove,
  onRemove,
}: {
  place: number
  count: number
  isOpen: boolean
  onEdit: () => void
  onMove: (by: 1 | -1) => void
  onRemove: () => void
}) {
  return (
    <div className="flex shrink-0 flex-wrap items-start justify-end max-sm:w-14">
      {!isOpen && (
        <ActionButton
          data-do="edit"
          label={a("plan.edit", { place })}
          variant="ghost"
          size="icon-sm"
          onClick={onEdit}
        >
          <PencilSimpleIcon />
        </ActionButton>
      )}
      <ActionButton
        data-do="up"
        label={a("plan.up", { place })}
        variant="ghost"
        size="icon-sm"
        unavailable={place === 1 ? a("plan.isFirst") : undefined}
        onClick={() => onMove(-1)}
      >
        <ArrowUpIcon />
      </ActionButton>
      <ActionButton
        data-do="down"
        label={a("plan.down", { place })}
        variant="ghost"
        size="icon-sm"
        unavailable={place === count ? a("plan.isLast") : undefined}
        onClick={() => onMove(1)}
      >
        <ArrowDownIcon />
      </ActionButton>
      <ActionButton
        label={a("plan.remove", { place })}
        variant="ghost"
        size="icon-sm"
        onClick={onRemove}
      >
        <TrashIcon />
      </ActionButton>
    </div>
  )
}

function Decision({
  id,
  plan,
  draft,
  changes,
  onChange,
  onSettled,
  onUndo,
}: {
  id: ConversationId
  plan: Plan
  draft: PlanDraft
  changes: PlanChanges
  onChange: (draft: PlanDraft) => void
  onSettled: () => void
  onUndo: () => void
}) {
  const { source, attempt } = useChat()
  const { row, isReady, press } = useDeliberatePress<HTMLDivElement>()
  const [isBusy, setIsBusy] = React.useState(false)
  const [message, setMessage] = React.useState<string | null>(null)
  const problemId = React.useId()
  const finished = finishPlan(plan, draft)
  const { problem } = finished
  const sum = requestsOf(draft.steps)
  const most = readCount(draft.requests, MOST.requests)

  const answer = (call: Promise<void>) => {
    setIsBusy(true)
    attempt(
      call.then(onSettled, (error: unknown) => {
        setIsBusy(false)
        throw error
      })
    )
  }
  const approve = () => {
    if (isBusy || finished.problem !== null) return
    const { steps, budget } = finished
    answer(
      source.answerPlan(id, plan.version, { approve: true, steps, budget })
    )
  }
  const decline = () => {
    if (isBusy) return
    const text = message?.trim() ?? ""
    answer(
      source.answerPlan(id, plan.version, {
        approve: false,
        message: text === "" ? null : text,
      })
    )
  }

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div
        role="group"
        aria-label={a("plan.budget")}
        className="flex flex-wrap items-center gap-x-4 gap-y-2"
      >
        <NumberField
          name={a("plan.requests")}
          value={draft.requests}
          isWrong={problem?.kind === "budget_requests"}
          problemId={problemId}
          onChange={(requests) => onChange({ ...draft, requests })}
        />
        <NumberField
          name={a("plan.minutes")}
          value={draft.minutes}
          isWrong={problem?.kind === "budget_minutes"}
          problemId={problemId}
          onChange={(minutes) => onChange({ ...draft, minutes })}
        />
        {plan.budget.cost && draft.cost !== null && (
          <NumberField
            name={a("plan.cost", { currency: plan.budget.cost.currency })}
            value={draft.cost}
            isWrong={problem?.kind === "budget_cost"}
            problemId={problemId}
            isDecimal
            onChange={(amount) => onChange({ ...draft, cost: amount })}
          />
        )}
      </div>
      {changes.hasBudget && (
        <p className="text-2xs text-muted-foreground">
          {a("plan.budgetWas", {
            requests: whole(plan.budget.requests),
            minutes: whole(plan.budget.minutes),
          })}
          {plan.budget.cost && `, ${cost(plan.budget.cost)}`}
        </p>
      )}
      {most !== null && sum > most && (
        <p className="text-2xs text-warning">
          {a("plan.sum", { sum: whole(sum), most: whole(most) })}
        </p>
      )}
      {changes.count > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p data-slot="plan-changes" className="min-w-40 flex-1">
            {a("plan.changes", { count: changes.count })}
          </p>
          <Button variant="ghost" size="sm" onClick={onUndo}>
            {a("plan.undo")}
          </Button>
        </div>
      )}
      <p
        id={problemId}
        className={
          problem === null
            ? "text-2xs text-muted-foreground"
            : "text-2xs text-destructive"
        }
      >
        {problem === null ? a("plan.budgetNote") : problemText(problem)}
      </p>
      {message === null ? (
        <Button
          variant="ghost"
          size="sm"
          className="-ml-2 self-start text-muted-foreground"
          onClick={() => setMessage("")}
        >
          {q("withMessage")}
        </Button>
      ) : (
        <Input
          autoFocus
          aria-label={q("message")}
          placeholder={q("message")}
          value={message}
          maxLength={MOST.length}
          className="h-6"
          onChange={(event) => setMessage(event.target.value)}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return
            if (event.key === "Escape") {
              event.stopPropagation()
              setMessage(null)
            }
            if (event.key === "Enter" && !event.repeat) decline()
          }}
        />
      )}
      <div
        ref={row}
        data-ready={(isReady && !isBusy) || undefined}
        className="flex flex-wrap justify-end gap-2"
      >
        <Button
          variant="outline"
          aria-disabled={isBusy || undefined}
          onClick={decline}
        >
          {message === null ? a("plan.decline") : q("sendDecline")}
        </Button>
        <Button
          aria-disabled={!isReady || isBusy || problem !== null || undefined}
          aria-describedby={problemId}
          {...press(approve)}
        >
          {a(changes.count > 0 ? "plan.approveChanged" : "plan.approve")}
        </Button>
      </div>
    </div>
  )
}

function NumberField({
  name,
  value,
  isWrong,
  problemId,
  isDecimal = false,
  onChange,
}: {
  name: string
  value: string
  isWrong: boolean
  problemId?: string
  isDecimal?: boolean
  onChange: (value: string) => void
}) {
  const id = React.useId()
  return (
    <span className="flex items-center gap-2">
      <label htmlFor={id}>{name}</label>
      <Input
        id={id}
        inputMode={isDecimal ? "decimal" : "numeric"}
        value={value}
        aria-invalid={isWrong || undefined}
        aria-describedby={problemId}
        className="h-6 w-20 text-right tabular-nums"
        onChange={(event) => onChange(event.target.value)}
      />
    </span>
  )
}
