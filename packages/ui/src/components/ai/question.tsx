import * as React from "react"
import { ChatCircleDotsIcon } from "@phosphor-icons/react"

import { Button } from "@rawbyte/ui/components/button"
import { Checkbox } from "@rawbyte/ui/components/checkbox"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"
import { Textarea } from "@rawbyte/ui/components/textarea"

/** One possible answer. */
export type QuestionChoice = {
  id: string
  label: React.ReactNode
  detail?: React.ReactNode
}

/**
 * A question by an agent. An answer gives information and never a permission, so it looks quieter
 * than a confirmation.
 */
export function Question({
  heading,
  position,
  text,
  choices,
  takesSeveral,
  takesText,
  labels,
  notice,
  isBusy,
  onAnswer,
  onSkip,
  ref,
}: {
  heading: string
  position?: string | undefined
  text: React.ReactNode
  choices: readonly QuestionChoice[]
  takesSeveral: boolean
  takesText: boolean
  labels: { text: string; answer: string; skip: string }
  /** Fixed words that say what an answer does not do. */
  notice: string
  isBusy: boolean
  onAnswer: (choices: string[], text: string | null) => void
  onSkip: () => void
  ref?: React.Ref<HTMLElement> | undefined
}) {
  const id = React.useId()
  const [chosen, setChosen] = React.useState<readonly string[]>([])
  const [written, setWritten] = React.useState("")
  const canAnswer = !isBusy && (chosen.length > 0 || written.trim() !== "")

  const rows = choices.map((choice) => {
    const isChosen = chosen.includes(choice.id)
    const control = takesSeveral ? (
      <Checkbox
        id={`${id}-${choice.id}`}
        checked={isChosen}
        onCheckedChange={(checked) =>
          setChosen((old) => [
            ...old.filter((other) => other !== choice.id),
            ...(checked === true ? [choice.id] : []),
          ])
        }
      />
    ) : (
      <RadioGroupItem id={`${id}-${choice.id}`} value={choice.id} />
    )
    return (
      <label
        key={choice.id}
        htmlFor={`${id}-${choice.id}`}
        data-chosen={isChosen || undefined}
        className="flex min-w-0 cursor-pointer items-start gap-2 border px-2 py-1 hover:bg-muted/50 data-chosen:border-foreground"
      >
        <span className="flex h-5 items-center">{control}</span>
        <span className="flex min-w-0 flex-col wrap-anywhere">
          <span>{choice.label}</span>
          {choice.detail !== undefined && (
            <span className="text-2xs text-muted-foreground">
              {choice.detail}
            </span>
          )}
        </span>
      </label>
    )
  })

  return (
    <section
      ref={ref}
      tabIndex={-1}
      data-slot="question"
      aria-labelledby={`${id}-text`}
      className="flex min-h-0 min-w-0 flex-col border-y bg-background text-xs/5 outline-none"
    >
      <header className="flex h-7 shrink-0 items-center gap-2 bg-muted px-3 text-2xs font-medium">
        <ChatCircleDotsIcon aria-hidden="true" className="size-3.5" />
        <span className="flex-1 truncate">{heading}</span>
        {position !== undefined && (
          <span className="tabular-nums">{position}</span>
        )}
      </header>
      <div className="flex min-h-0 flex-col gap-2 overflow-y-auto px-3 py-2">
        <h3 id={`${id}-text`} className="text-sm font-medium wrap-anywhere">
          {text}
        </h3>
        {choices.length > 0 &&
          (takesSeveral ? (
            <div
              role="group"
              aria-labelledby={`${id}-text`}
              className="flex flex-col gap-1"
            >
              {rows}
            </div>
          ) : (
            <RadioGroup
              aria-labelledby={`${id}-text`}
              value={chosen[0] ?? ""}
              onValueChange={(value) => setChosen([value])}
              className="gap-1"
            >
              {rows}
            </RadioGroup>
          ))}
        {takesText && (
          <Textarea
            aria-label={labels.text}
            placeholder={labels.text}
            value={written}
            className="min-h-8 shrink-0 py-1"
            onChange={(event) => setWritten(event.target.value)}
          />
        )}
        <p className="text-2xs text-muted-foreground">{notice}</p>
      </div>
      <div className="flex shrink-0 justify-end gap-2 border-t px-3 py-2">
        <Button variant="outline" disabled={isBusy} onClick={onSkip}>
          {labels.skip}
        </Button>
        <Button
          disabled={!canAnswer}
          onClick={() =>
            onAnswer([...chosen], written.trim() === "" ? null : written.trim())
          }
        >
          {labels.answer}
        </Button>
      </div>
    </section>
  )
}
