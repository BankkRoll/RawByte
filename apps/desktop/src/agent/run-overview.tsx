import * as React from "react"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { TaskItem, TaskList } from "@rawbyte/ui/components/ai/task"
import { Button } from "@rawbyte/ui/components/button"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { overviewOf } from "./overview"
import { PlanSteps } from "./plan-view"
import type { Message, MessageId } from "./source"
import { EvidenceList } from "./tool-view"

/** The plan, the specialists and the evidence of a run, beside the conversation. */
export function RunOverview({
  messages,
  onShow,
}: {
  messages: readonly Message[]
  onShow: (message: MessageId) => void
}) {
  const { openEvidence } = useChat()
  const { plan, specialists, evidence } = React.useMemo(
    () => overviewOf(messages),
    [messages]
  )
  return (
    <aside
      aria-label={a("overview.title")}
      className="flex size-full min-h-0 flex-col divide-y overflow-y-auto bg-sidebar text-xs/5"
    >
      <Section title={a("overview.plan")}>
        {plan ? (
          <>
            <p className="px-3 font-medium wrap-anywhere">
              <Prose text={plan.plan.goal.untrusted_content} />
            </p>
            <p className="px-3 pb-1 text-2xs text-muted-foreground">
              {a("plan.version", { version: plan.plan.version })}
              {` \u00b7 ${a(`plan.${plan.plan.state}`)}`}
            </p>
            <div className="px-1">
              <PlanSteps plan={plan.plan} />
            </div>
            <Button
              variant="outline"
              size="sm"
              className="mx-3 mt-2"
              onClick={() => onShow(plan.message)}
            >
              {a("overview.showPlan")}
            </Button>
          </>
        ) : (
          <Nothing text={a("overview.noPlan")} />
        )}
      </Section>
      {specialists.length > 0 && (
        <Section title={a("overview.agents")}>
          <TaskList className="px-1">
            {specialists.map(({ id, specialist }) => (
              <TaskItem
                key={id}
                state={specialist.state}
                stateName={a(`state.${specialist.state}`)}
                note={<Prose text={specialist.goal.untrusted_content} />}
              >
                {specialist.role}
              </TaskItem>
            ))}
          </TaskList>
        </Section>
      )}
      <Section title={a("overview.evidence")}>
        {evidence.length === 0 ? (
          <Nothing text={a("overview.noEvidence")} />
        ) : (
          <div className="px-2">
            <EvidenceList links={evidence} onOpen={openEvidence} />
          </div>
        )}
      </Section>
    </aside>
  )
}

function Section({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <section aria-label={title} className="flex flex-col pb-3">
      <h2 className="px-3 pt-2 pb-1 text-2xs text-muted-foreground">{title}</h2>
      {children}
    </section>
  )
}

function Nothing({ text }: { text: string }) {
  return <p className="px-3 text-muted-foreground">{text}</p>
}
