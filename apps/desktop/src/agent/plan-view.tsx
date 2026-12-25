import * as React from "react"
import { Plan as PlanBox } from "@rawbyte/ui/components/ai/plan"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { TaskItem, TaskList } from "@rawbyte/ui/components/ai/task"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { cost, readCount, whole } from "./format"
import type { Budget, ConversationId, Plan } from "./source"

/** The largest number that a budget field takes. */
const MOST = { requests: 100_000, minutes: 1_440 } as const

/** The plan with its steps, its budget and the decision about it. */
export function PlanView({ id, plan }: { id: ConversationId; plan: Plan }) {
  return (
    <PlanBox
      title={<Prose text={plan.goal.untrusted_content} />}
      version={a("plan.version", { version: plan.version })}
      status={<span className="font-medium">{a(`plan.${plan.state}`)}</span>}
      budget={
        plan.state !== "waiting" && (
          <span className="text-muted-foreground">
            {budgetText(plan.budget)}
          </span>
        )
      }
      actions={
        plan.state === "waiting" && (
          <PlanDecision key={plan.version} id={id} plan={plan} />
        )
      }
    >
      <PlanSteps plan={plan} />
      {plan.stop_when.length > 0 && (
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
      )}
    </PlanBox>
  )
}

/** The steps of a plan with their state. */
export function PlanSteps({ plan }: { plan: Plan }) {
  return (
    <TaskList>
      {plan.steps.map(({ id, text, state, note }) => (
        <TaskItem
          key={id}
          state={state}
          stateName={a(`state.${state}`)}
          note={note ? <Prose text={note.untrusted_content} /> : undefined}
        >
          <Prose text={text.untrusted_content} />
        </TaskItem>
      ))}
    </TaskList>
  )
}

function budgetText(budget: Budget): string {
  const values = {
    requests: whole(budget.requests),
    minutes: whole(budget.minutes),
  }
  return budget.cost === null
    ? a("plan.budgetText", values)
    : a("plan.budgetCost", { ...values, cost: cost(budget.cost) })
}

function PlanDecision({ id, plan }: { id: ConversationId; plan: Plan }) {
  const { source, attempt } = useChat()
  const fieldId = React.useId()
  const [requests, setRequests] = React.useState(String(plan.budget.requests))
  const [minutes, setMinutes] = React.useState(String(plan.budget.minutes))
  const most = readCount(requests, MOST.requests)
  const longest = readCount(minutes, MOST.minutes)
  const problem =
    most === null
      ? a("plan.badBudget", { most: whole(MOST.requests) })
      : longest === null
        ? a("plan.badBudget", { most: whole(MOST.minutes) })
        : null

  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        if (most === null || longest === null) return
        const budget = { ...plan.budget, requests: most, minutes: longest }
        attempt(source.answerPlan(id, plan.version, { approve: true, budget }))
      }}
    >
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Field
          id={`${fieldId}-requests`}
          name={a("plan.requests")}
          value={requests}
          isWrong={most === null}
          problemId={`${fieldId}-problem`}
          onChange={setRequests}
        />
        <Field
          id={`${fieldId}-minutes`}
          name={a("plan.minutes")}
          value={minutes}
          isWrong={longest === null}
          problemId={`${fieldId}-problem`}
          onChange={setMinutes}
        />
        {plan.budget.cost && (
          <span className="text-muted-foreground">
            {a("plan.cost", { currency: plan.budget.cost.currency })}{" "}
            {cost(plan.budget.cost)}
          </span>
        )}
      </div>
      <p
        id={`${fieldId}-problem`}
        className={
          problem === null
            ? "text-2xs text-muted-foreground"
            : "text-2xs text-destructive"
        }
      >
        {problem ?? a("plan.budgetNote")}
      </p>
      <div className="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="outline"
          onClick={() =>
            attempt(
              source.answerPlan(id, plan.version, {
                approve: false,
                message: null,
              })
            )
          }
        >
          {a("plan.decline")}
        </Button>
        <Button type="submit" disabled={problem !== null}>
          {a("plan.approve")}
        </Button>
      </div>
    </form>
  )
}

function Field({
  id,
  name,
  value,
  isWrong,
  problemId,
  onChange,
}: {
  id: string
  name: string
  value: string
  isWrong: boolean
  problemId: string
  onChange: (value: string) => void
}) {
  return (
    <span className="flex items-center gap-2">
      <label htmlFor={id}>{name}</label>
      <Input
        id={id}
        inputMode="numeric"
        value={value}
        aria-invalid={isWrong || undefined}
        aria-describedby={problemId}
        className="h-6 w-20 text-right tabular-nums"
        onChange={(event) => onChange(event.target.value)}
      />
    </span>
  )
}
