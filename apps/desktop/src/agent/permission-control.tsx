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
import { p } from "@/messages/permissions"
import { RuleList } from "@/permissions/rule-list"

import { useChat } from "./chat-context"
import type { AgentMode, ConversationId, Permissions } from "./source"
import { useNow } from "./use-now"

const MODES: readonly AgentMode[] = ["off", "watch", "ask", "auto_in_scope"]

/** Shows how much the agent may do, and every rule that a person gave it. */
export function PermissionControl({
  id,
  permissions,
  onManage,
}: {
  id: ConversationId
  permissions: Permissions
  /** Opens the permissions of the whole project in the settings. */
  onManage: () => void
}) {
  const now = useNow()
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
            {p("rules.title")}
          </h2>
          <RuleList
            rules={rules}
            now={now}
            onRevoke={(rule) => attempt(source.revokeRule(id, rule.id))}
          />
        </section>
        <div className="border-t p-2">
          <Button
            variant="outline"
            size="sm"
            className="w-full"
            onClick={onManage}
          >
            {p("manage")}
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  )
}
