import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import { cn } from "cn"

import { BrandMark } from "@/frame/brand-mark"
import { t } from "@/messages"
import { w } from "@/messages/welcome"

import {
  acceptance,
  type Answers,
  cleanName,
  hasAccepted,
  type Step,
  stepsFor,
  type WelcomeState,
} from "./state"
import { AiStep, ModeStep, ReadyStep, TermsStep, YouStep } from "./steps"

/** Where the app opens after the first start. */
export type Destination = "app" | "ai_settings"

/** Names the page. A person who accepted before sees that only the documents changed. */
function titleOf(step: Step, { answers, isFinished }: WelcomeState): string {
  if (step === "terms" && isFinished) return w("renewal.title")
  if (step === "ready" && answers.name) {
    return w("ready.titleNamed", { name: answers.name })
  }
  return w(`${step}.title`)
}

/**
 * The first start: one page after the other, over the whole window.
 *
 * It keeps every answer through `onChange`, so going back or closing the app loses nothing.
 */
export function Welcome({
  state,
  hasSaveFailed,
  onChange,
  onDone,
}: {
  state: WelcomeState
  /** Whether the last change will be lost when the app closes. */
  hasSaveFailed: boolean
  onChange: (state: WelcomeState) => void
  onDone: (destination: Destination) => void
}) {
  const { answers, step, isFinished } = state
  const titleId = React.useId()
  const title = React.useRef<HTMLHeadingElement>(null)
  const formId = React.useId()
  const scroller = React.useRef<HTMLDivElement>(null)
  const [isTicked, setIsTicked] = React.useState(() => hasAccepted(state))
  const [isMissing, setIsMissing] = React.useState(false)

  const steps: readonly Step[] = isFinished ? ["terms"] : stepsFor(answers)
  const index = steps.indexOf(step)

  // The title takes the focus, so a screen reader reads the new page from its start.
  React.useEffect(() => {
    title.current?.focus()
    scroller.current?.scrollTo(0, 0)
  }, [step])

  const change = (update: Partial<Answers>) =>
    onChange({ ...state, answers: { ...answers, ...update } })

  const finish = (destination: Destination) => {
    onChange({ ...state, isFinished: true })
    onDone(destination)
  }

  const goOn = () => {
    if (step === "terms") {
      if (!isTicked) {
        setIsMissing(true)
        scroller.current
          ?.querySelector<HTMLButtonElement>("[data-accept]")
          ?.focus()
        return
      }
      const accepted = hasAccepted(state)
        ? state.accepted
        : acceptance(new Date())
      onChange({ ...state, accepted, step: isFinished ? "terms" : "you" })
      if (isFinished) onDone("app")
      return
    }
    if (step === "ready") {
      finish(answers.ai === "later" ? "app" : "ai_settings")
      return
    }
    onChange({
      ...state,
      answers: { ...answers, name: cleanName(answers.name) },
      step: steps[index + 1] ?? step,
    })
  }

  return (
    <main
      aria-label={w("label")}
      className="flex h-dvh flex-col overflow-hidden bg-background text-foreground"
    >
      <div className="flex h-11 shrink-0 items-center justify-between gap-4 border-b px-4">
        <div className="flex items-center gap-3 text-sm font-medium">
          <BrandMark />
          {t("app.name")}
        </div>
        {steps.length > 1 && (
          <div className="flex items-center gap-3">
            <p className="text-2xs text-muted-foreground">
              {w("step", { current: index + 1, total: steps.length })}
            </p>
            <div aria-hidden="true" className="flex gap-1">
              {steps.map((name, place) => (
                <span
                  key={name}
                  className={cn(
                    "h-3 w-1.5",
                    place <= index ? "bg-link" : "bg-muted-foreground/40"
                  )}
                />
              ))}
            </div>
          </div>
        )}
      </div>

      <div ref={scroller} className="flex min-h-0 flex-1 overflow-y-auto">
        <div className="m-auto flex w-full max-w-[560px] flex-col gap-6 px-6 py-8">
          <h1
            ref={title}
            id={titleId}
            tabIndex={-1}
            className="text-base font-medium wrap-anywhere outline-none"
          >
            {titleOf(step, state)}
          </h1>
          {step === "terms" && (
            <TermsStep
              isRenewal={isFinished}
              isAccepted={isTicked}
              isMissing={isMissing}
              onAccept={(isAccepted) => {
                setIsTicked(isAccepted)
                setIsMissing(false)
                if (!isAccepted) onChange({ ...state, accepted: null })
              }}
            />
          )}
          {step === "you" && (
            <YouStep answers={answers} onChange={change} formId={formId} />
          )}
          {step === "ai" && (
            <AiStep answers={answers} onChange={change} titleId={titleId} />
          )}
          {step === "mode" && (
            <ModeStep answers={answers} onChange={change} titleId={titleId} />
          )}
          {step === "ready" && <ReadyStep answers={answers} />}
          {hasSaveFailed && (
            <p role="alert" className="border border-destructive p-3 text-xs/5">
              {w("saveFailed")}
            </p>
          )}
        </div>
      </div>

      <form
        id={formId}
        noValidate
        className="shrink-0 border-t"
        onSubmit={(event) => {
          event.preventDefault()
          goOn()
        }}
      >
        <div className="mx-auto flex w-full max-w-[560px] items-center justify-between gap-2 px-6 py-3">
          {index > 0 ? (
            <Button
              type="button"
              size="lg"
              variant="ghost"
              onClick={() =>
                onChange({ ...state, step: steps[index - 1] ?? step })
              }
            >
              {w("back")}
            </Button>
          ) : (
            <span />
          )}
          <div className="flex gap-2">
            {step === "ready" && answers.ai !== "later" && (
              <Button
                type="button"
                size="lg"
                variant="outline"
                onClick={() => finish("app")}
              >
                {w("ready.open")}
              </Button>
            )}
            <Button type="submit" size="lg">
              {step !== "ready"
                ? w("continue")
                : w(answers.ai === "later" ? "ready.open" : "ready.setUp")}
            </Button>
          </div>
        </div>
      </form>
    </main>
  )
}
