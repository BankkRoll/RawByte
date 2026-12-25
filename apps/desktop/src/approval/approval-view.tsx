import * as React from "react"
import {
  Confirmation,
  type ConfirmationAction,
} from "@rawbyte/ui/components/ai/confirmation"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"
import { cn } from "cn"

import { q } from "@/messages/approval"

import { QuestionBody, words } from "./question-body"
import {
  type ApprovalAnswer,
  ApprovalError,
  type ApprovalQuestion,
  type ApprovalSource,
  type Choice,
  isSameChoice,
  type OpenApproval,
} from "./source"

/** Timers cannot wait longer than this. */
const LONGEST_WAIT = 2 ** 31 - 1

const DAY = new Intl.DateTimeFormat("en", {
  dateStyle: "medium",
  timeStyle: "short",
  hourCycle: "h23",
})

/** What the last thing that went wrong was. */
type Problem = { kind: "load" | "answer"; reason: string }

const reasonOf = (error: unknown) =>
  error instanceof Error ? words(error.message) : ""

/**
 * Asks a person for an approval, inline, wherever it is needed. Give it the identifier as its key.
 *
 * SECURITY: every choice has a question of its own, which is read from the engine and shown before
 * its button works. Allowing needs the whole text to be read, and the answer names what was shown.
 *
 * @param props.hasFocus Whether refusing takes the focus. Only right where the person has just
 *   started the action.
 * @param props.say Lets a screen reader say why an answer did not arrive.
 */
export function ApprovalView({
  approval,
  source,
  position,
  hasFocus = false,
  say,
  className,
  ref,
}: {
  approval: OpenApproval
  source: ApprovalSource
  position?: string | undefined
  hasFocus?: boolean
  say?: ((text: string) => void) | undefined
  className?: string
  ref?: React.Ref<HTMLDivElement> | undefined
}) {
  const { id, choices } = approval
  const [choice, setChoice] = React.useState<Choice>(choices[0])
  const [round, setRound] = React.useState(0)
  const [isRenewed, setIsRenewed] = React.useState(false)
  const [isAnswering, setIsAnswering] = React.useState(false)
  const [problem, setProblem] = React.useState<Problem | null>(null)
  const [message, setMessage] = React.useState<string | null>(null)
  const [shown, setShown] = React.useState<{
    key: string
    question: ApprovalQuestion
  } | null>(null)
  const card = React.useRef<HTMLElement>(null)
  const hasSwitched = React.useRef(false)

  // A new description of the same approval means that its question may be another one, too.
  const key = JSON.stringify([approval, choice, round])
  const onLoaded = React.useEffectEvent((question: ApprovalQuestion) => {
    if (question.id !== id || !isSameChoice(question.choice, choice)) {
      setProblem({ kind: "load", reason: q("mismatch") })
      return
    }
    setProblem((old) => (old?.kind === "load" ? null : old))
    setShown({ key, question })
  })
  const onLoadFailed = React.useEffectEvent((error: unknown) =>
    setProblem({ kind: "load", reason: reasonOf(error) })
  )
  const load = React.useEffectEvent(() => source.question(id, choice))
  React.useEffect(() => {
    let isCurrent = true
    load().then(
      (question) => {
        if (isCurrent) onLoaded(question)
      },
      (error: unknown) => {
        if (isCurrent) onLoadFailed(error)
      }
    )
    return () => {
      isCurrent = false
    }
  }, [source, key])

  const isOver = useIsOver(shown?.question.ends ?? null)
  React.useEffect(() => {
    // The button that was pressed is gone, and the focus must not go with it.
    if (!hasSwitched.current) return
    hasSwitched.current = false
    card.current?.focus()
  }, [shown])

  const answer = (given: ApprovalAnswer) => {
    if (isAnswering) return
    setIsAnswering(true)
    setProblem(null)
    // After success the approval goes away. Until then a second press must do nothing.
    source.answer(id, given).catch((error: unknown) => {
      setIsAnswering(false)
      if (error instanceof ApprovalError && error.kind === "changed") {
        setIsRenewed(true)
        setRound((old) => old + 1)
        say?.(q("changed"))
        return
      }
      const reason = reasonOf(error)
      setProblem({ kind: "answer", reason })
      say?.(q("answerFailed", { reason }))
    })
  }
  const decline = () => {
    const text = message?.trim() ?? ""
    answer({ choice: "deny", message: text === "" ? null : text })
  }
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key !== "Escape" || event.defaultPrevented || event.repeat) return
    event.preventDefault()
    event.stopPropagation()
    decline()
  }

  const frame = (content: React.ReactNode) => (
    <div
      ref={ref}
      role="group"
      aria-label={words(shown?.question.sentence ?? approval.sentence)}
      tabIndex={-1}
      data-slot="approval"
      className={cn(
        "flex min-h-0 w-full min-w-0 flex-col outline-none focus-visible:ring-2 focus-visible:ring-ring",
        className
      )}
      onKeyDown={onKeyDown}
    >
      {content}
    </div>
  )

  if (problem?.kind === "load") {
    return frame(
      <div
        role="alert"
        data-slot="approval-problem"
        className="flex flex-col gap-2 border-y-2 border-foreground bg-background p-3 text-xs/5"
      >
        <p className="wrap-anywhere">
          {q("loadFailed", { reason: problem.reason })}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="outline" disabled={isAnswering} onClick={decline}>
            {q("decline")}
          </Button>
          <Button
            variant="outline"
            onClick={() => {
              setProblem(null)
              setRound((old) => old + 1)
            }}
          >
            {q("tryAgain")}
          </Button>
        </div>
      </div>
    )
  }
  if (!shown) {
    return frame(
      <p
        role="status"
        className="border-y-2 border-foreground bg-background p-3 text-xs/5 text-muted-foreground"
      >
        {q("loading")}
      </p>
    )
  }

  const { question } = shown
  // SECURITY: a change of the controls is allowed once or not at all, whatever is offered.
  const offered = question.changes.length > 0 ? [choices[0]] : choices
  const kinds = offered.filter((one) => one !== "once")
  const isKind = question.choice !== "once"
  const change = (next: Choice) => {
    hasSwitched.current = true
    setChoice(next)
  }
  const other = isKind ? offered.find((one) => one === "once") : kinds[0]

  const actions: ConfirmationAction[] = [
    {
      id: "decline",
      label: message === null ? words(question.refuse) : q("sendDecline"),
      variant: "outline",
      hasFocus,
      onPress: decline,
    },
    ...(other === undefined
      ? []
      : [
          {
            id: "other",
            label: q(isKind ? "onlyOnce" : "kind"),
            variant: "outline" as const,
            isOff: isOver,
            onPress: () => change(other),
          },
        ]),
    {
      id: "allow",
      label: words(question.allow),
      variant: question.is_high_risk ? "destructive" : "default",
      needsEnd: true,
      isOff: isOver,
      onPress: () =>
        answer({ choice: question.choice, fingerprint: question.fingerprint }),
    },
  ]
  const note = isOver
    ? q("over")
    : problem && q("answerFailed", { reason: problem.reason })

  return frame(
    <Confirmation
      ref={card}
      heading={question.heading}
      position={position}
      sentence={question.sentence}
      isHighRisk={question.is_high_risk}
      subject={question.fingerprint}
      cautions={[...(isRenewed ? [q("changed")] : []), ...question.cautions]}
      pledge={question.pledge ?? undefined}
      moreBelow={q("moreBelow")}
      actions={actions}
      isBusy={isAnswering || shown.key !== key}
      facts={
        <QuestionBody question={question}>
          {isKind && kinds.length > 1 && (
            <Reach choice={choice} kinds={kinds} onChange={setChoice} />
          )}
        </QuestionBody>
      }
    >
      {note !== null && (
        <p
          data-slot="approval-note"
          className="shrink-0 border-t px-3 py-1.5 wrap-anywhere text-destructive"
        >
          {note}
        </p>
      )}
      <div className="shrink-0 border-t px-3 py-1">
        {message === null ? (
          <Button
            variant="ghost"
            size="sm"
            className="-ml-2 text-muted-foreground"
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
            maxLength={2_000}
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
      </div>
    </Confirmation>
  )
}

/** Whether a time has passed. */
function useIsOver(ends: number | null): boolean {
  const [over, setOver] = React.useState<number | null>(null)
  React.useEffect(() => {
    if (ends === null) return
    const wait = Math.min(Math.max(ends - Date.now(), 0), LONGEST_WAIT)
    const timer = setTimeout(() => setOver(ends), wait)
    return () => clearTimeout(timer)
  }, [ends])
  return ends !== null && over === ends
}

function Reach({
  choice,
  kinds,
  onChange,
}: {
  choice: Choice
  kinds: readonly Choice[]
  onChange: (choice: Choice) => void
}) {
  const id = React.useId()
  const place = kinds.findIndex((one) => isSameChoice(one, choice))
  return (
    <RadioGroup
      aria-label={q("reach")}
      value={String(place)}
      className="mt-1 flex flex-wrap gap-x-4 gap-y-1"
      onValueChange={(value) => {
        const next = kinds[Number(value)]
        if (next !== undefined) onChange(next)
      }}
    >
      {kinds.map((kind, index) => (
        <label
          key={index}
          htmlFor={`${id}-${index}`}
          className="flex cursor-pointer items-center gap-1.5"
        >
          <RadioGroupItem id={`${id}-${index}`} value={String(index)} />
          {typeof kind === "object"
            ? q("reach.project", { time: DAY.format(kind.project_until) })
            : q("reach.run")}
        </label>
      ))}
    </RadioGroup>
  )
}
