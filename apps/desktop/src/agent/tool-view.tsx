import { FileTree } from "@rawbyte/ui/components/ai/file-tree"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { SafeCode } from "@rawbyte/ui/components/ai/safe-code"
import { SchemaDisplay } from "@rawbyte/ui/components/ai/schema-display"
import { SourceLink } from "@rawbyte/ui/components/ai/sources"
import { StackTrace } from "@rawbyte/ui/components/ai/stack-trace"
import { Terminal } from "@rawbyte/ui/components/ai/terminal"
import { TestResults } from "@rawbyte/ui/components/ai/test-results"
import { Tool, ToolSection } from "@rawbyte/ui/components/ai/tool"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { bytes, duration, whole } from "./format"
import type { EvidenceLink, ToolCall, ToolOutput } from "./source"

const CHECK_NAMES = {
  passed: "tool.passed",
  failed: "tool.checkFailed",
  skipped: "tool.skipped",
} as const

const STATE_NAMES = {
  preparing: "state.preparing",
  waiting: "state.needsYou",
  running: "state.running",
  done: "state.done",
  failed: "state.failed",
  declined: "state.declined",
} as const

/** One use of a tool, with everything that it read and returned. */
export function ToolView({ call }: { call: ToolCall }) {
  const { openEvidence } = useChat()
  return (
    <Tool
      state={call.state}
      stateName={a(STATE_NAMES[call.state])}
      name={call.tool}
      sentence={call.sentence}
      duration={
        call.duration_ms === null ? undefined : duration(call.duration_ms)
      }
    >
      {call.purpose && (
        <ToolSection title={a("tool.why")}>
          <p className="text-xs/5 wrap-anywhere text-muted-foreground">
            <Prose text={call.purpose.untrusted_content} />
          </p>
        </ToolSection>
      )}
      <ToolSection title={a("tool.input")}>
        <SafeCode text={call.input.untrusted_content} language="json" />
      </ToolSection>
      {call.error && (
        <p className="border border-destructive px-2 py-1 text-xs/5 wrap-anywhere text-destructive">
          {a(call.error.was_sent ? "tool.failedSent" : "tool.failed", {
            reason: call.error.reason,
          })}
          {call.error.next !== null && ` ${call.error.next}`}
        </p>
      )}
      {(call.output.length > 0 || call.state === "done") && (
        <ToolSection title={a("tool.output")}>
          {call.output.length === 0 && (
            <p className="text-xs/5 text-muted-foreground">
              {a("tool.noOutput")}
            </p>
          )}
          {call.output.map((output, index) => (
            <OutputView key={index} output={output} />
          ))}
        </ToolSection>
      )}
      {call.links.length > 0 && (
        <ToolSection title={a("tool.links")}>
          <EvidenceList links={call.links} onOpen={openEvidence} />
        </ToolSection>
      )}
    </Tool>
  )
}

/** Links to requests, findings and files. */
export function EvidenceList({
  links,
  onOpen,
}: {
  links: readonly (EvidenceLink & { mark?: string })[]
  onOpen: (link: EvidenceLink) => void
}) {
  return (
    <ul className="min-w-0">
      {links.map((link) => (
        <li key={`${link.mark ?? ""}:${link.kind}:${link.id}`}>
          <SourceLink
            kind={link.kind}
            kindName={a(`evidence.${link.kind}`)}
            {...(link.mark !== undefined && { mark: link.mark })}
            onOpen={() => onOpen(link)}
          >
            <Prose text={link.label.untrusted_content} />
          </SourceLink>
        </li>
      ))}
    </ul>
  )
}

function OutputView({ output }: { output: ToolOutput }) {
  const { openEvidence } = useChat()
  switch (output.kind) {
    case "text":
      return (
        <>
          {output.size_bytes !== null && (
            <p className="text-2xs text-muted-foreground">
              {a("tool.cut", { size: bytes(output.size_bytes) })}
            </p>
          )}
          <SafeCode
            text={output.text.untrusted_content}
            language={output.language ?? ""}
          />
        </>
      )
    case "exchanges":
      return <ExchangeRows output={output} />
    case "terminal":
      return (
        <Terminal
          command={output.command.untrusted_content}
          text={output.text.untrusted_content}
          exitCode={output.exit_code}
        />
      )
    case "checks": {
      const count = (result: string) =>
        output.checks.filter((check) => check.result === result).length
      return (
        <TestResults
          summary={a("tool.checks", {
            passed: count("passed"),
            failed: count("failed"),
            skipped: count("skipped"),
          })}
          checks={output.checks.map((check) => ({
            name: check.name,
            result: check.result,
            resultName: a(CHECK_NAMES[check.result]),
            duration:
              check.duration_ms === null
                ? undefined
                : duration(check.duration_ms),
            detail: check.detail ? (
              <Prose text={check.detail.untrusted_content} />
            ) : undefined,
          }))}
        />
      )
    }
    case "stack_trace":
      return <StackTrace text={output.text.untrusted_content} />
    case "files":
      return (
        <FileTree
          label={a("tool.files")}
          files={output.files.map(({ path, lines }) => ({
            path: path.untrusted_content,
            note: lines === null ? undefined : whole(lines),
          }))}
          onOpen={(path) =>
            openEvidence({
              kind: "file",
              id: path,
              label: { untrusted_content: path },
            })
          }
        />
      )
    case "endpoint":
      return (
        <SchemaDisplay
          method={output.method.untrusted_content}
          path={output.path.untrusted_content}
          parameters={output.parameters.map((parameter) => ({
            name: parameter.name.untrusted_content,
            place: parameter.place,
            type: parameter.type.untrusted_content,
            isRequired: parameter.is_required,
          }))}
        />
      )
  }
}

function ExchangeRows({
  output,
}: {
  output: Extract<ToolOutput, { kind: "exchanges" }>
}) {
  const { openEvidence } = useChat()
  return (
    <div className="min-w-0 border text-xs/5">
      <p className="border-b bg-muted/40 px-2 py-1 text-2xs text-muted-foreground">
        {a("tool.exchanges", {
          shown: whole(output.rows.length),
          total: whole(output.total),
        })}
      </p>
      <ul className="max-h-72 divide-y overflow-y-auto">
        {output.rows.map((row) => (
          <li key={row.id}>
            <button
              type="button"
              className="flex h-6 w-full min-w-0 cursor-pointer items-center gap-2 px-2 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
              onClick={() =>
                openEvidence({
                  kind: "exchange",
                  id: row.id,
                  label: {
                    untrusted_content: `${row.method.untrusted_content} ${row.path.untrusted_content}`,
                  },
                })
              }
            >
              <span className="w-12 shrink-0 truncate font-medium">
                <UntrustedText text={row.method.untrusted_content} limit={16} />
              </span>
              <span className="min-w-0 flex-1 truncate">
                <span className="text-muted-foreground">
                  <UntrustedText text={row.host.untrusted_content} />
                </span>
                <UntrustedText text={row.path.untrusted_content} />
              </span>
              <span className="shrink-0 tabular-nums">
                {row.status ?? a("tool.noStatus")}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  )
}
