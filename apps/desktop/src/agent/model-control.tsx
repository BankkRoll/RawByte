import * as React from "react"
import {
  type ModelGroup,
  ModelSelector,
} from "@rawbyte/ui/components/ai/model-selector"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Snippet } from "@rawbyte/ui/components/ai/snippet"
import { Button } from "@rawbyte/ui/components/button"
import { Switch } from "@rawbyte/ui/components/switch"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"

import { t } from "@/messages"
import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { modelFacts, moment } from "./format"
import { canUse, findModel, firstChoice } from "./model-choice"
import type { ConversationId, Model, ModelChoice, Provider } from "./source"
import { useLoaded } from "./use-loaded"

const keyOf = (provider: string, model: string) =>
  JSON.stringify([provider, model])

/** What a person must know about running their own installation. */
const OWN_TOOL = {
  claude_code: { name: "connect.claudeCode", text: "connect.claudeCodeText" },
  codex: { name: "connect.codex", text: "connect.codexText" },
} as const

/** Shows the model of the conversation, and changes it together with its options. */
export function ModelControl({
  id,
  choice,
  onManage,
}: {
  id: ConversationId
  choice: ModelChoice | null
  onManage: () => void
}) {
  const { source, attempt } = useChat()
  const [isOpen, setIsOpen] = React.useState(false)
  const read = React.useCallback(() => source.models(), [source])
  const [loaded, again] = useLoaded(read)
  React.useEffect(() => source.watchModels(again), [source, again])

  const list = loaded.state === "ready" ? loaded.value : null
  const chosen = findModel(list, choice)
  const name = chosen
    ? chosen.model.name.untrusted_content
    : (choice?.model ?? a("model.none"))
  const isLocalOnly = list?.is_local_only ?? false

  const groups: ModelGroup[] = (list?.providers ?? []).map((provider) => ({
    id: provider.id,
    title: <GroupTitle provider={provider} />,
    notice: <GroupNotice provider={provider} isLocalOnly={isLocalOnly} />,
    models: canUse(provider, isLocalOnly)
      ? provider.models.map((model) => ({
          key: keyOf(provider.id, model.id),
          name: <Prose text={model.name.untrusted_content} />,
          search: `${model.name.untrusted_content} ${model.id} ${provider.name}`,
          facts: modelFacts(model),
        }))
      : [],
  }))

  const choose = (key: string) => {
    for (const provider of list?.providers ?? []) {
      const model = provider.models.find(
        (candidate) => keyOf(provider.id, candidate.id) === key
      )
      if (model && canUse(provider, isLocalOnly)) {
        attempt(source.chooseModel(id, firstChoice(provider, model)))
      }
    }
  }

  return (
    <ModelSelector
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      label={a("model.label", {
        model: choice?.effort ? `${name} ${choice.effort}` : name,
      })}
      current={
        <>
          <Prose text={name} />
          {choice?.effort && (
            <span className="hidden text-muted-foreground @min-[20rem]/prompt:inline">
              {" "}
              {choice.effort}
            </span>
          )}
        </>
      }
      chosen={choice && keyOf(choice.provider, choice.model)}
      groups={groups}
      searchLabel={a("model.search")}
      emptyText={
        loaded.state === "failed"
          ? a("model.failed", { reason: loaded.reason })
          : a("model.noMatch")
      }
      header={
        <label className="flex shrink-0 cursor-pointer items-start gap-3 border-b px-3 py-2">
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="font-medium">{a("model.localOnly")}</span>
            <span className="text-2xs text-muted-foreground">
              {a("model.localOnlyText")}
            </span>
          </span>
          <Switch
            checked={isLocalOnly}
            onCheckedChange={(isOn) => attempt(source.setLocalOnly(isOn))}
          />
        </label>
      }
      footer={
        <div className="flex shrink-0 flex-col gap-2 border-t px-3 py-2">
          {chosen && choice && (
            <ModelOptions
              model={chosen.model}
              choice={choice}
              onChange={(change) =>
                attempt(source.chooseModel(id, { ...choice, ...change }))
              }
            />
          )}
          <Button
            variant="outline"
            size="sm"
            className="w-full"
            onClick={() => {
              setIsOpen(false)
              onManage()
            }}
          >
            {a("model.manage")}
          </Button>
        </div>
      }
      onChoose={choose}
    />
  )
}

function GroupTitle({ provider }: { provider: Provider }) {
  const { own_tool: tool, place } = provider
  return (
    <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
      <span className="text-foreground">
        {tool === null ? provider.name : t(OWN_TOOL[tool].name)}
      </span>
      <span className="text-2xs font-normal">
        {tool === null && a(`model.place.${place}`)}
        {provider.is_suggested && ` \u00b7 ${a("model.suggested")}`}
      </span>
    </span>
  )
}

function GroupNotice({
  provider,
  isLocalOnly,
}: {
  provider: Provider
  isLocalOnly: boolean
}) {
  const { state, place, own_tool: tool } = provider
  const isBlocked = isLocalOnly && place !== "this_computer"
  const problem = isBlocked ? a("model.blocked") : problemOf(provider)
  return (
    <div className="flex flex-col gap-1">
      {problem !== null && <p className="text-foreground">{problem}</p>}
      {!isBlocked && state.kind === "signed_out" && (
        <Snippet text={state.command} label={a("model.command")} />
      )}
      {tool !== null && <p>{t(OWN_TOOL[tool].text)}</p>}
    </div>
  )
}

function problemOf({ state, models }: Provider): string | null {
  switch (state.kind) {
    case "ready":
      return models.length === 0 ? a("model.noModels") : null
    case "checking":
      return a("model.checking")
    case "needs_key":
      return a("model.needsKey")
    case "signed_out":
      return a("model.signedOut", { command: state.command })
    case "not_found":
      return a("model.notFound")
    case "too_old":
      return a("model.tooOld", { found: state.found, needed: state.needed })
    case "plan_limit":
      return state.resets === null
        ? a("model.planLimit")
        : a("model.planLimitUntil", { time: moment(state.resets, Date.now()) })
    case "unavailable":
      return state.reason
  }
}

/** Only the options that the model has. */
function ModelOptions({
  model,
  choice,
  onChange,
}: {
  model: Model
  choice: ModelChoice
  onChange: (change: Partial<ModelChoice>) => void
}) {
  const effortId = React.useId()
  return (
    <>
      {model.can_use_tools === false && (
        <p className="text-2xs text-warning">{a("model.needsTools")}</p>
      )}
      {model.efforts.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span id={effortId}>{a("model.effort")}</span>
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            aria-labelledby={effortId}
            value={choice.effort ?? ""}
            onValueChange={(effort) => {
              if (effort !== "") onChange({ effort })
            }}
          >
            {model.efforts.map((effort) => (
              <ToggleGroupItem key={effort} value={effort}>
                {effort}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </div>
      )}
      {model.thinking === "switchable" && (
        <label className="flex cursor-pointer items-center justify-between gap-2">
          {a("model.thinking")}
          <Switch
            checked={choice.thinking ?? false}
            onCheckedChange={(thinking) => onChange({ thinking })}
          />
        </label>
      )}
    </>
  )
}
