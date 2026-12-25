import * as React from "react"
import {
  ChangeTable,
  Confirmation as ConfirmationBox,
  type ConfirmationAction,
  FactList,
} from "@rawbyte/ui/components/ai/confirmation"
import { Question as QuestionBox } from "@rawbyte/ui/components/ai/question"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { moment, whole } from "./format"
import type {
  Confirmation,
  ConfirmationAnswer,
  RuleReach,
  Untrusted,
} from "./source"
import type { Waiting } from "./waiting"

/** Targets shown before the rest is folded. */
const FIRST_TARGETS = 5

/** Shows one waiting thing. Give it the identifier of that thing as its key. */
export function WaitingDock({
  waiting,
  ref,
}: {
  waiting: Waiting
  ref?: React.Ref<HTMLElement>
}) {
  const { source, attempt } = useChat()
  const [isBusy, setIsBusy] = React.useState(false)
  const position =
    waiting.count > 1 ? a("ask.position", { count: waiting.count }) : undefined
  // After success the engine takes the entry away. Until then a second press must do nothing.
  const answer = (call: Promise<void>) => {
    setIsBusy(true)
    attempt(
      call.catch((error: unknown) => {
        setIsBusy(false)
        throw error
      })
    )
  }

  if (waiting.kind === "confirmation") {
    const { value } = waiting
    return (
      <ConfirmationView
        ref={ref}
        confirmation={value}
        position={position}
        isBusy={isBusy}
        onAnswer={(choice) =>
          answer(source.answerConfirmation(value.id, choice))
        }
      />
    )
  }
  const { value } = waiting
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
      isBusy={isBusy}
      onAnswer={(choices, text) =>
        answer(
          source.answerQuestion(value.id, { kind: "answer", choices, text })
        )
      }
      onSkip={() => answer(source.answerQuestion(value.id, { kind: "skip" }))}
    />
  )
}

const reachName = (reach: RuleReach, asked: number) =>
  reach.kind === "run"
    ? a("ask.reach.run")
    : a("ask.reach.project", { time: moment(reach.until, asked) })

function ConfirmationView({
  confirmation,
  position,
  isBusy,
  onAnswer,
  ref,
}: {
  confirmation: Confirmation
  position: string | undefined
  isBusy: boolean
  onAnswer: (answer: ConfirmationAnswer) => void
  ref?: React.Ref<HTMLElement> | undefined
}) {
  const { requester, change } = confirmation
  // SECURITY: a change of the controls is allowed once or not at all, whatever the engine offers.
  const rule = change === null ? confirmation.rule : null
  const [reach, setReach] = React.useState(0)
  const [message, setMessage] = React.useState<string | null>(null)
  const chosenReach = rule?.reaches[reach]
  const decline = () => {
    const text = message?.trim() ?? ""
    onAnswer({ choice: "decline", message: text === "" ? null : text })
  }

  const actions: ConfirmationAction[] = [
    {
      id: "decline",
      label: a(message === null ? "ask.decline" : "ask.sendDecline"),
      variant: "outline",
      onPress: decline,
    },
  ]
  if (chosenReach) {
    actions.push({
      id: "kind",
      label: a("ask.kind"),
      variant: "outline",
      onPress: () => onAnswer({ choice: "kind", reach: chosenReach }),
    })
  }
  actions.push({
    id: "once",
    label: a(change === null ? "ask.once" : "ask.confirmChange"),
    variant: confirmation.risk === "high" ? "destructive" : "default",
    onPress: () => onAnswer({ choice: "once" }),
  })

  return (
    <ConfirmationBox
      {...(ref !== undefined && { ref })}
      heading={a(requester.is_outside ? "ask.headingOutside" : "ask.heading", {
        requester: requester.name,
      })}
      position={position}
      sentence={confirmation.sentence}
      isHighRisk={confirmation.risk === "high"}
      statementTitle={a("ask.statement", { requester: requester.name })}
      {...(confirmation.statement && {
        statement: <Prose text={confirmation.statement.untrusted_content} />,
      })}
      actions={actions}
      isBusy={isBusy}
      className="max-h-full"
      facts={
        <>
          {change && (
            <ChangeTable
              names={{
                what: a("ask.what"),
                before: a("ask.before"),
                after: a("ask.after"),
                none: a("ask.nothing"),
              }}
              lines={change.map(({ label, before, after }) => ({
                label,
                before: before && (
                  <UntrustedText text={before.untrusted_content} />
                ),
                after: after && (
                  <UntrustedText text={after.untrusted_content} />
                ),
              }))}
            />
          )}
          <FactList facts={factsOf(confirmation)} />
          {rule && (
            <RuleOffer
              words={rule.words}
              maxUses={rule.max_uses}
              reaches={rule.reaches.map((one) =>
                reachName(one, confirmation.asked)
              )}
              reach={reach}
              onReachChange={setReach}
            />
          )}
        </>
      }
    >
      <div className="shrink-0 border-t px-3 py-1">
        {message === null ? (
          <Button
            variant="ghost"
            size="sm"
            className="-ml-2 text-muted-foreground"
            onClick={() => setMessage("")}
          >
            {a("ask.withMessage")}
          </Button>
        ) : (
          <Input
            autoFocus
            aria-label={a("ask.message")}
            placeholder={a("ask.message")}
            value={message}
            maxLength={2_000}
            className="h-6"
            onChange={(event) => setMessage(event.target.value)}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return
              if (event.key === "Escape") setMessage(null)
              if (event.key === "Enter" && !event.repeat && !isBusy) decline()
            }}
          />
        )}
      </div>
    </ConfirmationBox>
  )
}

function factsOf(confirmation: Confirmation) {
  const { targets, details, reasons, requests, expires } = confirmation
  const facts: { label: string; value: React.ReactNode }[] = []
  if (targets.length > 0) {
    facts.push({
      label: a("ask.targets"),
      value: <Targets targets={targets} />,
    })
  }
  for (const { label, value } of details) {
    facts.push({
      label,
      value: <UntrustedText text={value.untrusted_content} />,
    })
  }
  if (confirmation.secret !== null) {
    facts.push({ label: a("ask.secret"), value: confirmation.secret })
  }
  if (requests > 0) {
    facts.push({ label: a("ask.requests"), value: whole(requests) })
  }
  facts.push({
    label: a("ask.risk"),
    value: (
      <span
        className={
          confirmation.risk === "high" ? "text-destructive" : undefined
        }
      >
        {a(`ask.risk.${confirmation.risk}`)}
      </span>
    ),
  })
  if (confirmation.undo_note !== null) {
    facts.push({ label: a("ask.undo"), value: confirmation.undo_note })
  }
  if (reasons.length > 0) {
    facts.push({ label: a("ask.reasons"), value: reasons.join(" ") })
  }
  if (expires !== null) {
    facts.push({
      label: a("ask.expires"),
      value: moment(expires, confirmation.asked),
    })
  }
  return facts
}

function Targets({ targets }: { targets: readonly Untrusted<string>[] }) {
  const [isOpen, setIsOpen] = React.useState(false)
  const shown = isOpen ? targets : targets.slice(0, FIRST_TARGETS)
  const rest = targets.length - shown.length
  return (
    <ul>
      {shown.map((target, index) => (
        <li key={index}>
          <UntrustedText text={target.untrusted_content} />
        </li>
      ))}
      {rest > 0 && (
        <li>
          <Button variant="outline" size="xs" onClick={() => setIsOpen(true)}>
            {a("ask.moreTargets", { count: whole(rest) })}
          </Button>
        </li>
      )}
    </ul>
  )
}

function RuleOffer({
  words,
  maxUses,
  reaches,
  reach,
  onReachChange,
}: {
  words: string
  maxUses: number | null
  reaches: readonly string[]
  reach: number
  onReachChange: (reach: number) => void
}) {
  const id = React.useId()
  return (
    <div className="border-l-2 pl-3">
      <p className="text-2xs text-muted-foreground">{a("ask.kindRule")}</p>
      <p className="wrap-anywhere">
        {words} {maxUses !== null && a("ask.uses", { count: maxUses })}
      </p>
      <RadioGroup
        aria-label={a("ask.reach")}
        value={String(reach)}
        className="mt-1 flex flex-wrap gap-x-4 gap-y-1"
        onValueChange={(value) => onReachChange(Number(value))}
      >
        {reaches.map((name, index) => (
          <label
            key={name}
            htmlFor={`${id}-${index}`}
            className="flex cursor-pointer items-center gap-1.5"
          >
            <RadioGroupItem id={`${id}-${index}`} value={String(index)} />
            {name}
          </label>
        ))}
      </RadioGroup>
    </div>
  )
}
