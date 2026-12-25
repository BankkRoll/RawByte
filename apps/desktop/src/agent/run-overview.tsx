import * as React from "react"
import {
  CheckIcon,
  CircleDashedIcon,
  QuestionIcon,
  XIcon,
} from "@phosphor-icons/react"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { SourceLink } from "@rawbyte/ui/components/ai/sources"
import { TaskItem, TaskList } from "@rawbyte/ui/components/ai/task"
import { Button } from "@rawbyte/ui/components/button"
import { Progress } from "@rawbyte/ui/components/progress"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { overviewOf } from "./overview"
import { PlanSteps } from "./plan-view"
import { whole } from "./format"
import type { FindingReview, Message, MessageId, RunCoverage } from "./source"
import { EvidenceList } from "./tool-view"

/** The plan, the specialists and the evidence of a run, beside the conversation. */
export function RunOverview({
  messages,
  reviews,
  coverage,
  onShow,
}: {
  messages: readonly Message[]
  reviews: readonly FindingReview[] | null
  coverage: RunCoverage | null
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
      {reviews && reviews.length > 0 && (
        <Section title={a("overview.reviews")}>
          <Reviews reviews={reviews} />
        </Section>
      )}
      {coverage && (
        <Section title={a("overview.coverage")}>
          <Coverage coverage={coverage} />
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

const VERDICTS = {
  waiting: { icon: CircleDashedIcon, tone: "text-muted-foreground" },
  confirms: { icon: CheckIcon, tone: "text-success" },
  doubts: { icon: QuestionIcon, tone: "text-warning" },
  rejects: { icon: XIcon, tone: "text-destructive" },
} as const

function Reviews({ reviews }: { reviews: readonly FindingReview[] }) {
  const { openEvidence } = useChat()
  return (
    <ul className="flex flex-col gap-2 px-2">
      {reviews.map(({ finding, votes }) => (
        <li key={finding.id} className="min-w-0">
          <SourceLink
            kind={finding.kind}
            kindName={a(`evidence.${finding.kind}`)}
            onOpen={() => openEvidence(finding)}
          >
            <Prose text={finding.label.untrusted_content} />
          </SourceLink>
          <ul>
            {votes.map(({ reviewer, verdict, reason }, index) => {
              const { icon: VerdictIcon, tone } = VERDICTS[verdict]
              return (
                <li key={index} className="flex min-w-0 gap-2 px-1 py-0.5">
                  <VerdictIcon
                    aria-hidden="true"
                    className={`mt-0.75 size-3.5 shrink-0 ${tone}`}
                  />
                  <span className="min-w-0 flex-1 wrap-anywhere">
                    {reviewer}
                    {reason && (
                      <span className="block text-2xs text-muted-foreground">
                        <Prose text={reason.untrusted_content} />
                      </span>
                    )}
                  </span>
                  <span className="shrink-0 text-2xs/5 text-muted-foreground">
                    {a(`overview.verdict.${verdict}`)}
                  </span>
                </li>
              )
            })}
          </ul>
        </li>
      ))}
    </ul>
  )
}

function Coverage({ coverage }: { coverage: RunCoverage }) {
  const { tested, total, gaps } = coverage
  const text = a("overview.tested", {
    tested: whole(tested),
    total: whole(total),
  })
  return (
    <div className="flex min-w-0 flex-col gap-2 px-3">
      <p>{text}</p>
      <Progress
        aria-label={a("overview.coverage")}
        aria-valuetext={text}
        value={total > 0 ? Math.min((tested / total) * 100, 100) : 0}
      />
      {gaps.length > 0 && (
        <div>
          <h3 className="text-2xs text-muted-foreground">
            {a("overview.gaps")}
          </h3>
          <ul>
            {gaps.map(({ label, reason }, index) => (
              <li key={index} className="py-0.5 wrap-anywhere">
                <Prose text={label.untrusted_content} />
                <span className="block text-2xs text-muted-foreground">
                  {reason}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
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
