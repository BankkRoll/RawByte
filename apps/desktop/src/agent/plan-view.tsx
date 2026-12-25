import * as React from "react"
import { Plan as PlanBox } from "@rawbyte/ui/components/ai/plan"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { TaskItem, TaskList } from "@rawbyte/ui/components/ai/task"

import { a } from "@/messages/agent"

import { contentOf } from "./plan-draft"
import { PlanEditor, StepFacts, StopConditions } from "./plan-editor"
import { budgetText } from "./plan-words"
import type { ConversationId, Plan, PlanStep } from "./source"

/** The plan with its steps, its budget and the decision about it. */
export function PlanView({ id, plan }: { id: ConversationId; plan: Plan }) {
  const content = React.useMemo(() => contentOf(plan), [plan])
  if (plan.state === "waiting") {
    return <PlanEditor key={content} id={id} plan={plan} content={content} />
  }
  return (
    <PlanBox
      title={<Prose text={plan.goal.untrusted_content} />}
      version={a("plan.version", { version: plan.version })}
      status={<span className="font-medium">{a(`plan.${plan.state}`)}</span>}
      budget={
        <span className="text-muted-foreground">{budgetText(plan.budget)}</span>
      }
    >
      <PlanSteps plan={plan} hasFacts />
      <StopConditions plan={plan} />
    </PlanBox>
  )
}

/**
 * The steps of a plan with their state.
 *
 * @param props.hasFacts Whether each step says how much it may send, and where.
 */
export function PlanSteps({
  plan,
  hasFacts = false,
}: {
  plan: Plan
  hasFacts?: boolean
}) {
  return (
    <TaskList>
      {plan.steps.map((step) => (
        <TaskItem
          key={step.id}
          state={step.state}
          stateName={a(`state.${step.state}`)}
          {...((hasFacts || step.note !== null || step.origin !== "agent") && {
            note: <StepNote step={step} hasFacts={hasFacts} />,
          })}
        >
          <Prose text={step.text.untrusted_content} />
        </TaskItem>
      ))}
    </TaskList>
  )
}

function StepNote({ step, hasFacts }: { step: PlanStep; hasFacts: boolean }) {
  const { origin, note, requests, targets } = step
  return (
    <>
      {origin !== "agent" && (
        <span className="block">{a(`plan.origin.${origin}`)}</span>
      )}
      {note && (
        <span className="block">
          <Prose text={note.untrusted_content} />
        </span>
      )}
      {hasFacts && (
        <StepFacts
          requests={requests}
          targets={targets.map((target) => target.untrusted_content)}
        />
      )}
    </>
  )
}
