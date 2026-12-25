import * as React from "react"
import {
  ArrowClockwiseIcon,
  PencilSimpleIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Agent } from "@rawbyte/ui/components/ai/agent"
import { Artifact } from "@rawbyte/ui/components/ai/artifact"
import {
  AttachmentChip,
  Attachments,
} from "@rawbyte/ui/components/ai/attachments"
import {
  ChainOfThought,
  ChainOfThoughtStep,
} from "@rawbyte/ui/components/ai/chain-of-thought"
import {
  ChatMessage,
  ChatMessageActions,
  ChatMessageHeader,
} from "@rawbyte/ui/components/ai/chat-message"
import { Checkpoint } from "@rawbyte/ui/components/ai/checkpoint"
import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { Disclosure } from "@rawbyte/ui/components/ai/disclosure"
import { Reasoning } from "@rawbyte/ui/components/ai/reasoning"
import { Prose, Response } from "@rawbyte/ui/components/ai/response"
import { SafeCode } from "@rawbyte/ui/components/ai/safe-code"
import { Shimmer } from "@rawbyte/ui/components/ai/shimmer"
import { InlineCitation } from "@rawbyte/ui/components/ai/sources"
import { TaskItem, TaskList } from "@rawbyte/ui/components/ai/task"
import { ToolGroup } from "@rawbyte/ui/components/ai/tool"
import { Button } from "@rawbyte/ui/components/button"
import { Textarea } from "@rawbyte/ui/components/textarea"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { a } from "@/messages/agent"

import { attachmentKey, openable } from "./attachment-key"
import { useChat } from "./chat-context"
import { cost, duration, fullTime, moment, tokens } from "./format"
import { groupParts } from "./part-groups"
import { PlanView } from "./plan-view"
import type { ConversationId, Message, Part, Source } from "./source"
import { EvidenceList, ToolView } from "./tool-view"

/** Tool calls of one group that are shown before the rest is folded. */
const FIRST_CALLS = 6

/**
 * One message with everything in it.
 *
 * @param props.canChange Whether it can be edited or tried again now.
 * @param props.isMatch Whether the search points at it.
 */
export const MessageView = React.memo(function MessageView({
  id,
  message,
  now,
  canChange,
  isMatch,
}: {
  id: ConversationId
  message: Message
  /** The current day, so that a message shows either a time or a date. */
  now: number
  canChange: boolean
  isMatch: boolean
}) {
  const { source, attempt, openEvidence } = useChat()
  const [isEditing, setIsEditing] = React.useState(false)
  const isPerson = message.author === "person"
  const text = message.parts
    .flatMap((part) =>
      part.kind === "text" ? part.text.untrusted_content : []
    )
    .join("\n\n")
  const isStreaming = message.state.kind === "streaming"

  return (
    <ChatMessage
      author={message.author}
      className={
        isMatch
          ? "relative before:absolute before:inset-y-0 before:left-0 before:w-0.5 before:bg-link"
          : ""
      }
    >
      <ChatMessageHeader>
        <span className="font-medium text-foreground">
          {a(isPerson ? "message.you" : "message.agent")}
        </span>
        {message.model !== null && (
          <span className="min-w-0 truncate">
            <Prose text={message.model} />
          </span>
        )}
        <time
          dateTime={new Date(message.time).toISOString()}
          title={fullTime(message.time)}
          className="shrink-0 tabular-nums"
        >
          {moment(message.time, now)}
        </time>
        {!isStreaming && (
          <ChatMessageActions>
            {text !== "" && <CopyButton text={text} />}
            {isPerson && canChange && (
              <ActionButton
                label={a("message.edit")}
                variant="ghost"
                size="icon-xs"
                onClick={() => setIsEditing(true)}
              >
                <PencilSimpleIcon />
              </ActionButton>
            )}
            {!isPerson && canChange && (
              <ActionButton
                label={a("message.retry")}
                variant="ghost"
                size="icon-xs"
                onClick={() => attempt(source.retry(id, message.id))}
              >
                <ArrowClockwiseIcon />
              </ActionButton>
            )}
          </ChatMessageActions>
        )}
      </ChatMessageHeader>

      {message.attachments.length > 0 && (
        <Attachments label={a("message.attachments")}>
          {message.attachments.map((attachment) => (
            <AttachmentChip
              key={attachmentKey(attachment)}
              kind={attachment.kind}
              {...openable(attachment, openEvidence)}
            >
              <Prose text={attachment.label.untrusted_content} />
            </AttachmentChip>
          ))}
        </Attachments>
      )}

      {isEditing ? (
        <EditMessage
          text={text}
          onCancel={() => setIsEditing(false)}
          onSend={(changed) => {
            setIsEditing(false)
            attempt(source.edit(id, message.id, changed))
          }}
        />
      ) : (
        groupParts(message.parts).map((group) =>
          group.kind === "tools" ? (
            <ToolCalls key={group.id} parts={group.parts} />
          ) : (
            <PartView
              key={group.part.id}
              id={id}
              part={group.part}
              now={now}
              isPerson={isPerson}
              isOpen={isStreaming && group.part === message.parts.at(-1)}
            />
          )
        )
      )}
      <MessageEnd message={message} />
    </ChatMessage>
  )
})

function ToolCalls({ parts }: { parts: Extract<Part, { kind: "tool" }>[] }) {
  const [isOpen, setIsOpen] = React.useState(false)
  // The newest calls stay visible, because they show what happens now.
  const hidden = isOpen ? 0 : Math.max(parts.length - FIRST_CALLS, 0)
  return (
    <ToolGroup>
      {parts.length > FIRST_CALLS && (
        <Button
          variant="ghost"
          size="sm"
          className="w-full justify-start text-muted-foreground"
          aria-expanded={isOpen}
          onClick={() => setIsOpen((old) => !old)}
        >
          {isOpen
            ? a("part.showLess")
            : a("part.showAll", {
                calls: a("part.toolCalls", { count: parts.length }),
              })}
        </Button>
      )}
      {parts.slice(hidden).map(({ id, call }) => (
        <ToolView key={id} call={call} />
      ))}
    </ToolGroup>
  )
}

function PartView({
  id,
  part,
  now,
  isPerson,
  isOpen,
}: {
  id: ConversationId
  part: Exclude<Part, { kind: "tool" }>
  now: number
  isPerson: boolean
  isOpen: boolean
}) {
  const { source, attempt } = useChat()
  switch (part.kind) {
    case "text":
      return isPerson ? (
        <p dir="auto" className="text-xs/5 wrap-anywhere whitespace-pre-wrap">
          {part.text.untrusted_content.split("\n").map((line, index) => (
            <React.Fragment key={index}>
              {index > 0 && "\n"}
              <Prose text={line} />
            </React.Fragment>
          ))}
        </p>
      ) : (
        <TextPart part={part} isOpen={isOpen} />
      )
    case "reasoning":
      return <ReasoningPart part={part} />
    case "plan":
      return <PlanView id={id} plan={part.plan} />
    case "tasks": {
      const done = part.tasks.filter(({ state }) => state === "done").length
      return (
        <Disclosure
          isBoxed
          defaultOpen
          summary={<Prose text={part.title.untrusted_content} />}
          end={a("part.tasks", { done, count: part.tasks.length })}
        >
          <TaskList className="py-1">
            {part.tasks.map((task) => (
              <TaskItem
                key={task.id}
                state={task.state}
                stateName={a(`state.${task.state}`)}
              >
                <Prose text={task.text.untrusted_content} />
              </TaskItem>
            ))}
          </TaskList>
        </Disclosure>
      )
    }
    case "specialist": {
      const { specialist } = part
      return (
        <Agent
          role={specialist.role}
          goal={<Prose text={specialist.goal.untrusted_content} />}
          state={specialist.state}
          stateName={a(`state.${specialist.state}`)}
          end={
            <>
              <span>{a("agent.calls", { count: specialist.tool_calls })}</span>
              {specialist.duration_ms !== null && (
                <span>{duration(specialist.duration_ms)}</span>
              )}
            </>
          }
          lists={[
            { title: a("agent.tools"), entries: specialist.tools },
            { title: a("agent.limits"), entries: specialist.limits },
          ]}
        />
      )
    }
    case "draft":
      return (
        <Artifact
          kind={a(`draft.${part.draft.kind}`)}
          title={<Prose text={part.draft.title.untrusted_content} />}
          version={a("draft.version", { version: part.draft.version })}
          actions={
            <Button
              variant="outline"
              size="sm"
              onClick={() => source.takeOver(part.draft)}
            >
              {a("draft.open")}
            </Button>
          }
        >
          <SafeCode
            text={part.draft.text.untrusted_content}
            language={part.draft.language}
          />
        </Artifact>
      )
    case "decision":
      return (
        <p className="border-l-2 border-foreground pl-3 text-xs/5 wrap-anywhere">
          <span className="font-medium">
            {a(`decision.${part.decision.answer}`)}
          </span>{" "}
          <time
            dateTime={new Date(part.decision.time).toISOString()}
            title={fullTime(part.decision.time)}
          >
            {moment(part.decision.time, now)}
          </time>
          <span className="text-muted-foreground">
            {": "}
            <UntrustedText text={part.decision.sentence} limit={Infinity} />
            {part.decision.detail !== null && (
              <>
                {" "}
                <Prose text={part.decision.detail} />
              </>
            )}
          </span>
        </p>
      )
    case "checkpoint":
      return (
        <Checkpoint
          name={<Prose text={part.name} />}
          branchLabel={a("part.branch")}
          onBranch={() => attempt(source.branch(id, part.id))}
        />
      )
  }
}

function TextPart({
  part,
  isOpen,
}: {
  part: Extract<Part, { kind: "text" }>
  isOpen: boolean
}) {
  const { askAddress, openEvidence } = useChat()
  const { sources } = part
  const renderCitation = React.useCallback(
    (mark: string) => {
      const found = sources.find((source) => source.mark === mark)
      return found ? <CitationOf source={found} /> : null
    },
    [sources]
  )
  return (
    <>
      <Response
        text={part.text.untrusted_content}
        isOpen={isOpen}
        onOpenAddress={askAddress}
        renderCitation={renderCitation}
      />
      {sources.length > 0 && (
        <Disclosure
          summary={
            <span className="text-muted-foreground">
              {a("part.sources", { count: sources.length })}
            </span>
          }
        >
          <EvidenceList
            links={sources.map(({ mark, evidence }) => ({ ...evidence, mark }))}
            onOpen={openEvidence}
          />
        </Disclosure>
      )}
    </>
  )
}

function CitationOf({ source }: { source: Source }) {
  const { openEvidence } = useChat()
  const { mark, evidence, excerpt } = source
  return (
    <InlineCitation
      mark={mark}
      label={`${a("ui.citation", { mark })}: ${a(`evidence.${evidence.kind}`)}`}
      onOpen={() => openEvidence(evidence)}
      preview={
        <>
          <p className="font-medium wrap-anywhere">
            <Prose text={evidence.label.untrusted_content} />
          </p>
          {excerpt && (
            <p className="max-h-40 overflow-y-auto border-l-2 pl-2 wrap-anywhere text-muted-foreground">
              <Prose text={excerpt.untrusted_content} />
            </p>
          )}
        </>
      }
    />
  )
}

const noCitation = () => null

function ReasoningPart({
  part,
}: {
  part: Extract<Part, { kind: "reasoning" }>
}) {
  const { askAddress } = useChat()
  const body = (text: string, isOpen: boolean) => (
    <Response
      text={text}
      isOpen={isOpen}
      onOpenAddress={askAddress}
      renderCitation={noCitation}
    />
  )
  const [first] = part.steps
  return (
    <Reasoning
      isRunning={part.is_running}
      summary={
        part.is_running
          ? a("part.thinking")
          : part.duration_ms === null
            ? a("part.thoughtOnly")
            : a("part.thought", { duration: duration(part.duration_ms) })
      }
      end={
        part.steps.length > 1
          ? a("part.steps", { count: part.steps.length })
          : undefined
      }
    >
      {part.steps.length > 1 ? (
        <ChainOfThought>
          {part.steps.map(({ title, text }, index) => (
            <ChainOfThoughtStep
              key={index}
              title={
                title ? <Prose text={title.untrusted_content} /> : undefined
              }
            >
              {body(
                text.untrusted_content,
                part.is_running && index === part.steps.length - 1
              )}
            </ChainOfThoughtStep>
          ))}
        </ChainOfThought>
      ) : (
        first && body(first.text.untrusted_content, part.is_running)
      )}
    </Reasoning>
  )
}

function MessageEnd({ message }: { message: Message }) {
  const { state, usage } = message
  switch (state.kind) {
    case "streaming":
      return (
        <p className="h-5 text-xs/5 text-muted-foreground">
          <Shimmer>{a("message.waiting")}</Shimmer>
        </p>
      )
    case "complete":
      return (
        usage && (
          <p className="h-5 text-2xs/5 text-muted-foreground tabular-nums">
            {a("message.usage", {
              input: tokens(usage.input),
              output: tokens(usage.output),
            })}
            {usage.cost && ` \u00b7 ${cost(usage.cost)}`}
          </p>
        )
      )
    case "stopped":
      return <Ending text={a("message.stopped")} />
    case "failed":
      return (
        <Ending
          isError
          text={a("message.failed", { reason: state.reason })}
          detail={state.detail?.untrusted_content}
        />
      )
    case "refused":
      return (
        <Ending
          text={`${a("message.refused")} ${a("message.refusedNext")}`}
          detail={state.detail.untrusted_content}
        />
      )
  }
}

/** Says why an answer ended early. The words of a provider are quoted apart from our own. */
function Ending({
  text,
  detail,
  isError = false,
}: {
  text: string
  detail?: string | undefined
  isError?: boolean
}) {
  return (
    <div
      data-error={isError || undefined}
      className="flex min-w-0 gap-2 border px-2 py-1 text-xs/5 data-error:border-destructive"
    >
      <WarningCircleIcon
        aria-hidden="true"
        className="mt-0.75 size-3.5 shrink-0 text-muted-foreground"
      />
      <div className="min-w-0 flex-1 wrap-anywhere">
        <p>{text}</p>
        {detail !== undefined && (
          <p className="max-h-24 overflow-y-auto text-muted-foreground">
            {a("message.providerSays")}: <Prose text={detail} />
          </p>
        )}
      </div>
    </div>
  )
}

function EditMessage({
  text,
  onSend,
  onCancel,
}: {
  text: string
  onSend: (text: string) => void
  onCancel: () => void
}) {
  const [value, setValue] = React.useState(text)
  const isEmpty = value.trim() === ""
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        if (!isEmpty) onSend(value)
      }}
    >
      <Textarea
        autoFocus
        aria-label={a("message.editLabel")}
        value={value}
        className="max-h-64 bg-background"
        onChange={(event) => setValue(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") onCancel()
        }}
      />
      <p className="text-2xs text-muted-foreground">{a("message.editNote")}</p>
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" size="sm" onClick={onCancel}>
          {a("chat.cancel")}
        </Button>
        <Button type="submit" size="sm" disabled={isEmpty}>
          {a("message.sendEdit")}
        </Button>
      </div>
    </form>
  )
}
