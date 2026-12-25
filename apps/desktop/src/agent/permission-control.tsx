import * as React from "react"
import { CaretDownIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@rawbyte/ui/components/popover"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { moment } from "./format"
import type {
  AgentMode,
  ConversationId,
  PermissionRule,
  Permissions,
} from "./source"

const MODES: readonly AgentMode[] = ["off", "watch", "ask", "auto_in_scope"]

/** Shows how much the agent may do, and every rule that a person gave it. */
export function PermissionControl({
  id,
  permissions,
}: {
  id: ConversationId
  permissions: Permissions
}) {
  const { source, attempt } = useChat()
  const fieldId = React.useId()
  const { mode, rules } = permissions
  const name = a(`mode.${mode}`)
  const extra = rules.length === 0 ? "" : ` +${rules.length}`

  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="sm"
          aria-label={a("mode.label", { mode: `${name}${extra}` })}
        >
          {name}
          {extra !== "" && (
            <span className="text-muted-foreground tabular-nums">{extra}</span>
          )}
          <CaretDownIcon />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        side="top"
        aria-labelledby={`${fieldId}-title`}
        className="max-h-(--radix-popover-content-available-height) w-96 max-w-[calc(100vw-1rem)] gap-0 overflow-y-auto p-0 text-xs/5"
      >
        <h2 id={`${fieldId}-title`} className="px-3 pt-2 pb-1 font-medium">
          {a("mode.title")}
        </h2>
        <RadioGroup
          aria-labelledby={`${fieldId}-title`}
          value={mode}
          className="gap-0"
          onValueChange={(value) => {
            const next = MODES.find((candidate) => candidate === value)
            if (next) attempt(source.setMode(id, next))
          }}
        >
          {MODES.map((candidate) => (
            <label
              key={candidate}
              htmlFor={`${fieldId}-${candidate}`}
              className="flex cursor-pointer items-start gap-2 px-3 py-1 hover:bg-muted"
            >
              <span className="flex h-5 items-center">
                <RadioGroupItem
                  id={`${fieldId}-${candidate}`}
                  value={candidate}
                  aria-label={a(`mode.${candidate}`)}
                  aria-describedby={`${fieldId}-${candidate}-text`}
                />
              </span>
              <span className="flex min-w-0 flex-col">
                <span>{a(`mode.${candidate}`)}</span>
                <span
                  id={`${fieldId}-${candidate}-text`}
                  className="text-2xs text-muted-foreground"
                >
                  {a(`mode.${candidate}Text`)}
                </span>
              </span>
            </label>
          ))}
        </RadioGroup>
        <p className="border-t px-3 py-2 text-2xs text-muted-foreground">
          {a("mode.always")}
        </p>
        <section aria-labelledby={`${fieldId}-rules`} className="border-t">
          <h2 id={`${fieldId}-rules`} className="px-3 pt-2 font-medium">
            {a("rules.title", { count: rules.length })}
          </h2>
          {rules.length === 0 ? (
            <p className="px-3 pb-2 text-2xs text-muted-foreground">
              {a("rules.none")}
            </p>
          ) : (
            <ul className="divide-y">
              {rules.map((rule) => (
                <RuleRow
                  key={rule.id}
                  rule={rule}
                  onRevoke={() => attempt(source.revokeRule(id, rule.id))}
                />
              ))}
            </ul>
          )}
        </section>
      </PopoverContent>
    </Popover>
  )
}

function RuleRow({
  rule,
  onRevoke,
}: {
  rule: PermissionRule
  onRevoke: () => void
}) {
  const uses =
    rule.max_uses === null
      ? a("rules.uses", { count: rule.uses })
      : a("rules.usesOf", { used: rule.uses, most: rule.max_uses })
  const end =
    rule.ends === null
      ? a("rules.endsWithRun")
      : a("rules.ends", { time: moment(rule.ends, rule.created) })
  return (
    <li className="flex min-w-0 items-start gap-2 px-3 py-2">
      <span className="flex min-w-0 flex-1 flex-col wrap-anywhere">
        <span>{rule.words}</span>
        <span className="text-2xs text-muted-foreground">
          {[a("rules.holder", { holder: rule.holder }), end, uses].join(
            " \u00b7 "
          )}
        </span>
      </span>
      <Button
        variant="destructive"
        size="sm"
        aria-label={a("rules.revokeLabel", { rule: rule.words })}
        onClick={onRevoke}
      >
        {a("rules.revoke")}
      </Button>
    </li>
  )
}
