import * as React from "react"
import { Checkbox } from "@rawbyte/ui/components/checkbox"
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@rawbyte/ui/components/field"
import { Input } from "@rawbyte/ui/components/input"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"

import { useEngineStatus } from "@/engine/status"
import { t } from "@/messages"
import { a } from "@/messages/agent"
import { w } from "@/messages/welcome"
import { useAppearance } from "@/settings/appearance-context"

import { ChoiceList } from "./choice-list"
import { PageLink } from "./page-link"
import {
  AI_CHOICES,
  type AiChoice,
  type Answers,
  LEGAL,
  MAX_NAME,
  MODES,
} from "./state"

const THEMES = ["dark", "light", "system"] as const

const AI_TEXT = {
  later: { title: w("ai.later"), text: w("ai.laterText") },
  api_key: { title: t("connect.apiKey"), text: t("connect.apiKeyText") },
  local: { title: t("connect.local"), text: t("connect.localText") },
  claude_code: {
    title: t("connect.claudeCode"),
    text: t("connect.claudeCodeText"),
  },
  codex: { title: t("connect.codex"), text: t("connect.codexText") },
} as const satisfies Record<AiChoice, { title: string; text: string }>

type AnswerProps = {
  answers: Answers
  onChange: (change: Partial<Answers>) => void
}

/** Both documents and the box to accept them. */
export function TermsStep({
  isRenewal,
  isAccepted,
  isMissing,
  onAccept,
}: {
  /** Whether the person accepted an earlier version before. */
  isRenewal: boolean
  isAccepted: boolean
  /** Whether the person tried to go on without accepting. */
  isMissing: boolean
  onAccept: (isAccepted: boolean) => void
}) {
  const id = React.useId()
  return (
    <>
      <p className="text-sm">{w(isRenewal ? "renewal.text" : "terms.text")}</p>
      <p className="text-xs/5 text-muted-foreground">{w("terms.duty")}</p>
      <div className="flex flex-col gap-3 border p-4">
        <p className="text-xs/5">{w("terms.read")}</p>
        <PageLink
          page="terms"
          note={w("terms.version", { date: LEGAL.terms })}
        />
        <PageLink
          page="privacy"
          note={w("terms.version", { date: LEGAL.privacy })}
        />
        <p className="text-xs/5 text-muted-foreground">{w("terms.license")}</p>
      </div>
      <Field data-invalid={isMissing}>
        <div className="flex items-start gap-2">
          <Checkbox
            id={`${id}-accept`}
            data-accept=""
            className="mt-0.5"
            checked={isAccepted}
            aria-required="true"
            aria-invalid={isMissing}
            aria-describedby={isMissing ? `${id}-missing` : undefined}
            onCheckedChange={(checked) => onAccept(checked === true)}
          />
          <FieldLabel
            htmlFor={`${id}-accept`}
            className="leading-5 has-data-checked:bg-transparent"
          >
            {w("terms.accept")}
          </FieldLabel>
        </div>
        {isMissing && (
          <FieldError id={`${id}-missing`}>{w("terms.required")}</FieldError>
        )}
      </Field>
    </>
  )
}

/** The name for the AI, and the theme, which changes at once. */
export function YouStep({
  answers,
  onChange,
  formId,
}: AnswerProps & {
  /** The form that Enter in the field submits. */
  formId: string
}) {
  const id = React.useId()
  const { appearance, change } = useAppearance()
  return (
    <>
      <Field>
        <FieldLabel htmlFor={`${id}-name`}>{w("you.name")}</FieldLabel>
        <Input
          id={`${id}-name`}
          form={formId}
          className="h-8"
          value={answers.name}
          maxLength={MAX_NAME}
          autoComplete="off"
          spellCheck={false}
          placeholder={w("you.namePlaceholder")}
          aria-describedby={`${id}-name-text`}
          onChange={(event) => onChange({ name: event.target.value })}
        />
        <FieldDescription id={`${id}-name-text`}>
          {w("you.nameText")}
        </FieldDescription>
      </Field>
      <Field>
        <p id={`${id}-theme`} className="text-xs/5 font-medium">
          {w("you.theme")}
        </p>
        <ToggleGroup
          type="single"
          variant="outline"
          spacing={0}
          className="w-auto self-start"
          aria-labelledby={`${id}-theme`}
          value={appearance.theme}
          onValueChange={(next) => {
            const theme = THEMES.find((candidate) => candidate === next)
            if (theme) change({ theme })
          }}
        >
          {THEMES.map((theme) => (
            <ToggleGroupItem key={theme} value={theme}>
              {t(`settings.theme.${theme}`)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </Field>
    </>
  )
}

/** How to connect an AI, or not. No key is entered here. */
export function AiStep({
  answers,
  onChange,
  titleId,
}: AnswerProps & { titleId: string }) {
  return (
    <>
      <p className="text-xs/5 text-muted-foreground">{w("ai.text")}</p>
      <ChoiceList
        labelledBy={titleId}
        choices={AI_CHOICES.map((value) => ({ value, ...AI_TEXT[value] }))}
        value={answers.ai}
        onChange={(ai) => onChange({ ai })}
      />
      <p className="text-xs/5 text-muted-foreground">{w("ai.next")}</p>
    </>
  )
}

/** The permission mode that new conversations start with. */
export function ModeStep({
  answers,
  onChange,
  titleId,
}: AnswerProps & { titleId: string }) {
  return (
    <>
      <p className="text-xs/5 text-muted-foreground">{w("mode.text")}</p>
      <ChoiceList
        labelledBy={titleId}
        choices={MODES.map((value) => ({
          value,
          title: a(`mode.${value}`),
          text: a(`mode.${value}Text`),
        }))}
        value={answers.mode}
        onChange={(mode) => onChange({ mode })}
      />
      <p className="text-xs/5 text-muted-foreground">{a("mode.always")}</p>
    </>
  )
}

/** The answers once more, and links to the documentation. */
export function ReadyStep({ answers }: { answers: Answers }) {
  const engineStatus = useEngineStatus()
  const { appearance } = useAppearance()
  const rows = [
    [w("ready.name"), answers.name || w("ready.noName")],
    [w("ready.theme"), t(`settings.theme.${appearance.theme}`)],
    [w("ready.ai"), AI_TEXT[answers.ai].title],
    ...(answers.ai === "later"
      ? []
      : [[w("ready.mode"), a(`mode.${answers.mode}`)]]),
  ]
  return (
    <>
      <p className="text-xs/5 text-muted-foreground">{w("ready.text")}</p>
      <dl className="border text-xs/5">
        {rows.map(([name, value]) => (
          <div
            key={name}
            className="flex justify-between gap-4 border-b px-3 py-2 last:border-b-0"
          >
            <dt className="shrink-0 text-muted-foreground">{name}</dt>
            <dd className="min-w-0 text-right wrap-anywhere">{value}</dd>
          </div>
        ))}
      </dl>
      {engineStatus === "disconnected" && (
        <p className="border border-l-2 border-l-warning p-3 text-xs/5">
          {t("engine.explanation")}
        </p>
      )}
      <div className="flex flex-col gap-2">
        <h2 className="text-xs/5 font-medium">{w("ready.docs")}</h2>
        <PageLink page="https_capture" />
        <PageLink page="first_test" />
        <PageLink page="connect_ai" />
      </div>
    </>
  )
}
