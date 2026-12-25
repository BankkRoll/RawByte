/** One sample for each chat component, named after its file. */
import * as React from "react"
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
import {
  ChangeTable,
  Confirmation,
  FactList,
} from "@rawbyte/ui/components/ai/confirmation"
import { Context } from "@rawbyte/ui/components/ai/context"
import { Conversation } from "@rawbyte/ui/components/ai/conversation"
import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { Disclosure } from "@rawbyte/ui/components/ai/disclosure"
import { FileTree } from "@rawbyte/ui/components/ai/file-tree"
import { ModelSelector } from "@rawbyte/ui/components/ai/model-selector"
import { Plan } from "@rawbyte/ui/components/ai/plan"
import { PromptInput } from "@rawbyte/ui/components/ai/prompt-input"
import { Question } from "@rawbyte/ui/components/ai/question"
import { Queue } from "@rawbyte/ui/components/ai/queue"
import { Reasoning } from "@rawbyte/ui/components/ai/reasoning"
import { Response } from "@rawbyte/ui/components/ai/response"
import { SafeCode } from "@rawbyte/ui/components/ai/safe-code"
import { SchemaDisplay } from "@rawbyte/ui/components/ai/schema-display"
import { Shimmer } from "@rawbyte/ui/components/ai/shimmer"
import { Snippet } from "@rawbyte/ui/components/ai/snippet"
import { InlineCitation, SourceLink } from "@rawbyte/ui/components/ai/sources"
import { StackTrace } from "@rawbyte/ui/components/ai/stack-trace"
import { Suggestions } from "@rawbyte/ui/components/ai/suggestion"
import { TaskItem, TaskList } from "@rawbyte/ui/components/ai/task"
import { Terminal } from "@rawbyte/ui/components/ai/terminal"
import { TestResults } from "@rawbyte/ui/components/ai/test-results"
import { Tool, ToolGroup, ToolSection } from "@rawbyte/ui/components/ai/tool"
import { Button } from "@rawbyte/ui/components/button"
import { AiLabelsContext } from "@rawbyte/ui/lib/ai-labels"

import { AI_LABELS } from "@/agent/labels"

import { addressOf } from "../traffic/messages"
import { HOSTILE_TEXT } from "./sample-messages"

const nothing = () => undefined
const KEYS = Array.from({ length: 200 }, (_, index) => `Message ${index + 1}`)

const STATES = ["done", "running", "waiting", "blocked", "changed"] as const

function PromptSample() {
  const [value, setValue] = React.useState("")
  return (
    <PromptInput
      className="w-full"
      label="Message"
      placeholder="Ask, or describe a test"
      value={value}
      onChange={setValue}
      onSend={nothing}
      attachments={
        <Attachments label="Attached">
          <AttachmentChip
            kind="exchange"
            removeLabel="Remove"
            onRemove={nothing}
          >
            GET /v1/orders/1042
          </AttachmentChip>
        </Attachments>
      }
      controls={
        <Button size="sm" className="ml-auto">
          Send
        </Button>
      }
    />
  )
}

function SelectorSample() {
  const [isOpen, setIsOpen] = React.useState(true)
  return (
    <div className="mt-96">
      <ModelSelector
        isOpen={isOpen}
        onOpenChange={setIsOpen}
        label="Model: Sample Large 2"
        current="Sample Large 2"
        chosen="large"
        searchLabel="Search models"
        emptyText="No model matches."
        onChoose={nothing}
        groups={[
          {
            id: "local",
            title: "On this computer",
            models: [
              {
                key: "small",
                name: "sample-coder:8b",
                search: "sample-coder",
                facts: ["8B, Q4_K_M", "Loaded"],
              },
            ],
          },
          {
            id: "keyed",
            title: "Sample provider",
            models: [
              {
                key: "large",
                name: "Sample Large 2",
                search: "large",
                facts: ["200K context"],
              },
            ],
          },
          {
            id: "keyless",
            title: "Second provider",
            notice: "Needs an API key.",
            models: [],
          },
        ]}
      />
    </div>
  )
}

const SAMPLES: Readonly<Record<string, () => React.ReactNode>> = {
  agent: () => (
    <Agent
      role="Verifier"
      goal="Repeat the finding from a clean session"
      state="running"
      stateName="Running"
      end="3 calls"
      lists={[{ title: "Tools", entries: ["replay_send", "compare_run"] }]}
    />
  ),
  artifact: () => (
    <Artifact
      kind="Finding draft"
      title="Orders are readable by other buyers"
      version="Version 1"
      actions={
        <Button size="sm" variant="outline">
          Open in editor
        </Button>
      }
    >
      <SafeCode text={"## Impact\n\nAny buyer can read every order."} />
    </Artifact>
  ),
  attachments: () => (
    <Attachments label="Attached">
      <AttachmentChip kind="exchange" onOpen={nothing}>
        GET /v1/orders/1042
      </AttachmentChip>
      <AttachmentChip kind="file" removeLabel="Remove" onRemove={nothing}>
        openapi.yaml
      </AttachmentChip>
    </Attachments>
  ),
  "chain-of-thought": () => (
    <ChainOfThought>
      <ChainOfThoughtStep title="Reading the traffic">
        Both accounts use the same endpoint.
      </ChainOfThoughtStep>
      <ChainOfThoughtStep title="Choosing a test">
        One request is enough.
      </ChainOfThoughtStep>
    </ChainOfThought>
  ),
  "chat-message": () => (
    <ChatMessage author="person" className="w-full">
      <ChatMessageHeader>
        <span>You</span>
        <ChatMessageActions>
          <CopyButton text="Hello" />
        </ChatMessageActions>
      </ChatMessageHeader>
      <p className="text-xs/5">Check the order endpoint.</p>
    </ChatMessage>
  ),
  checkpoint: () => (
    <Checkpoint
      name="Before the write test"
      branchLabel="Branch from here"
      onBranch={nothing}
    />
  ),
  confirmation: () => (
    <Confirmation
      heading="Rawbyte asks"
      position="1 of 2"
      sentence="Change the scope of this project"
      isHighRisk
      subject="scope"
      cautions={["The new scope covers every host below sample.test."]}
      pledge="By confirming you state that you have permission to test it."
      moreBelow="More below"
      isBusy={false}
      className="w-full"
      facts={
        <>
          <ChangeTable
            names={{
              what: "What",
              before: "Now",
              after: "After",
              none: "Nothing",
            }}
            lines={[{ label: "Host", before: null, after: "*.sample.test" }]}
          />
          <FactList facts={[{ label: "Risk", value: "High" }]} />
        </>
      }
      actions={[
        {
          id: "no",
          label: "Decline",
          variant: "outline",
          onPress: nothing,
        },
        {
          id: "yes",
          label: "Confirm change",
          variant: "destructive",
          onPress: nothing,
        },
      ]}
    />
  ),
  context: () => (
    <Context share={0.42} text="42%" label="Context 42% used">
      <p>84K of 200K tokens</p>
    </Context>
  ),
  conversation: () => (
    <div className="flex h-96 w-full flex-col border">
      <Conversation keys={KEYS}>
        {(key) => <p className="px-3 py-2 text-xs/5">{key}</p>}
      </Conversation>
    </div>
  ),
  "copy-button": () => <CopyButton text={"visible\u200b"} />,
  disclosure: () => (
    <Disclosure isBoxed summary="Details" end="1.2 s" className="w-full">
      <p className="p-2 text-xs/5">Everything about it.</p>
    </Disclosure>
  ),
  "file-tree": () => (
    <FileTree
      label="Files"
      onOpen={nothing}
      files={[
        { path: "src/orders/get.ts", note: "84" },
        { path: "src/index.ts", note: "31" },
      ]}
    />
  ),
  "model-selector": () => <SelectorSample />,
  plan: () => (
    <Plan
      title="Find out whether orders are checked"
      version="Plan 2"
      status={<span>Approved</span>}
      budget={<span>40 requests, 15 minutes</span>}
    >
      <TaskList>
        <TaskItem state="done" stateName="Done">
          Find order requests
        </TaskItem>
      </TaskList>
    </Plan>
  ),
  "prompt-input": () => <PromptSample />,
  question: () => (
    <Question
      heading="Question from the agent"
      text="Which account owns the test data?"
      choices={[
        { id: "a", label: "Buyer A", detail: "Has 12 orders" },
        { id: "b", label: "Buyer B" },
      ]}
      takesSeveral={false}
      takesText
      labels={{ text: "Your answer", answer: "Answer", skip: "Skip" }}
      notice="An answer gives information. It allows nothing."
      isBusy={false}
      onAnswer={nothing}
      onSkip={nothing}
    />
  ),
  queue: () => (
    <Queue
      title="Next in line: 2"
      entries={[
        { id: "1", text: "Then test the invoices" },
        { id: "2", text: "Write the report" },
      ]}
      labels={{ moveUp: "Send earlier", remove: "Remove" }}
      onMoveUp={nothing}
      onRemove={nothing}
    />
  ),
  reasoning: () => (
    <Reasoning summary="Thought for 8.4 s">
      <p className="text-xs/5">The order number is a plain counter.</p>
    </Reasoning>
  ),
  response: () => (
    <Response
      text={HOSTILE_TEXT}
      onOpenAddress={nothing}
      renderCitation={() => null}
    />
  ),
  "safe-code": () => (
    <SafeCode
      className="w-full"
      language="json"
      text={'{\n  "id": 1042,\n  "owner": "buyer-a"\n}'}
    />
  ),
  "schema-display": () => (
    <SchemaDisplay
      method="GET"
      path="/v1/orders/{id}"
      parameters={[
        { name: "id", place: "path", type: "integer", isRequired: true },
      ]}
    />
  ),
  shimmer: () => <Shimmer>Working</Shimmer>,
  snippet: () => <Snippet text="claude" label="Command" />,
  sources: () => (
    <div className="w-full text-xs/5">
      <p>
        The server returned the order
        <InlineCitation
          mark="1"
          label="Source 1"
          preview="GET /v1/orders/1042"
          onOpen={nothing}
        />
      </p>
      <SourceLink kind="exchange" mark="1" kindName="Request" onOpen={nothing}>
        GET /v1/orders/1042
      </SourceLink>
    </div>
  ),
  "stack-trace": () => (
    <StackTrace
      text={
        "TypeError: order.owner is undefined\n    at check (/srv/app/orders.js:42:13)\n    at next (/srv/node_modules/express/lib/router.js:284:7)"
      }
    />
  ),
  suggestion: () => (
    <Suggestions
      label="Ways to begin"
      suggestions={["Map the API", "Explain the last failed request"]}
      onChoose={nothing}
    />
  ),
  task: () => (
    <TaskList>
      {STATES.map((state) => (
        <TaskItem key={state} state={state} stateName={state}>
          Task that is {state}
        </TaskItem>
      ))}
    </TaskList>
  ),
  terminal: () => (
    <Terminal
      command="httpx -l hosts.txt"
      text={`\u001b[32m${addressOf("api.sample.test")}\u001b[0m [200]`}
      exitCode={0}
    />
  ),
  "test-results": () => (
    <TestResults
      summary="1 passed, 1 failed"
      checks={[
        { name: "Buyer B reads", result: "passed", resultName: "Passed" },
        {
          name: "Signed-out reader",
          result: "failed",
          resultName: "Failed",
          detail: "Expected 401, got 200",
        },
      ]}
    />
  ),
  tool: () => (
    <ToolGroup className="w-full">
      <Tool
        defaultOpen
        state="done"
        stateName="Done"
        name="replay_send"
        sentence="Replayed GET /v1/orders/1042"
        duration="112 ms"
      >
        <ToolSection title="Input">
          <SafeCode text='{ "identity": "Buyer B" }' language="json" />
        </ToolSection>
      </Tool>
    </ToolGroup>
  ),
}

/** The samples by name, such as `ai/plan`. */
export const AI_SAMPLES: Readonly<Record<string, () => React.ReactNode>> =
  Object.fromEntries(
    Object.entries(SAMPLES).map(([name, Sample]) => [
      `ai/${name}`,
      () => (
        <AiLabelsContext value={AI_LABELS}>
          <Sample />
        </AiLabelsContext>
      ),
    ])
  )
