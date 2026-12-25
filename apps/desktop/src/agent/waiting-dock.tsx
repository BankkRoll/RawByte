import * as React from "react"
import { Question as QuestionBox } from "@rawbyte/ui/components/ai/question"
import { Prose } from "@rawbyte/ui/components/ai/response"

import { ApprovalView } from "@/approval/approval-view"
import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import type { QuestionAnswer } from "./source"
import type { Waiting } from "./waiting"

/** Shows one waiting thing. Give it the identifier of that thing as its key. */
export function WaitingDock({
  waiting,
  ref,
}: {
  waiting: Waiting
  ref?: React.Ref<HTMLDivElement>
}) {
  const { source, attempt, say } = useChat()
  const [isBusy, setIsBusy] = React.useState(false)
  const position =
    waiting.count > 1 ? a("ask.position", { count: waiting.count }) : undefined

  if (waiting.kind === "approval") {
    return (
      <ApprovalView
        ref={ref}
        approval={waiting.value}
        source={source.approvals}
        position={position}
        say={say}
      />
    )
  }
  const { value } = waiting
  // After success the engine takes the entry away. Until then a second press must do nothing.
  const answer = (given: QuestionAnswer) => {
    setIsBusy(true)
    attempt(
      source.answerQuestion(value.id, given).catch((error: unknown) => {
        setIsBusy(false)
        throw error
      })
    )
  }
  return (
    <QuestionBox
      ref={ref}
      heading={a("question.heading", { requester: value.requester.name })}
      position={position}
      text={<Prose text={value.text.untrusted_content} />}
      choices={value.choices.map(({ id, label, detail }) => ({
        id,
        label: <Prose text={label.untrusted_content} />,
        ...(detail && { detail: <Prose text={detail.untrusted_content} /> }),
      }))}
      takesSeveral={value.takes_several}
      takesText={value.takes_text}
      labels={{
        text: a("question.text"),
        answer: a("question.answer"),
        skip: a("question.skip"),
      }}
      notice={value.notice}
      isBusy={isBusy}
      onAnswer={(choices, text) => answer({ kind: "answer", choices, text })}
      onSkip={() => answer({ kind: "skip" })}
    />
  )
}
