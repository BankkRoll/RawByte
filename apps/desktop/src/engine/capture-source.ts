/**
 * The proxy of one project, controlled through the engine.
 *
 * - Every call names the project, and every decision names the run of the proxy, so a late click
 *   decides nothing in another project or in a later run.
 * - Notices carry no content. They only lead to another reading.
 */
import {
  type CommandName,
  EngineError,
  type Input,
  type Notice,
  type ProjectId,
} from "@rawbyte/protocol"

import { ApprovalError } from "@/approval/source"
import type { CaptureSource, WaitingContent } from "@/capture/source"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { readBytes } from "@/traffic/message-document"

import { createApprovalSource } from "./approval-source"
import type { Caller } from "./project-client"

/**
 * Connects the proxy controls to the engine.
 *
 * @param client Client of the engine that has the project open.
 * @param project The open project. Create another source when another one is opened.
 */
export function createCaptureSource(
  client: Caller,
  project: ProjectId
): CaptureSource {
  const call = <Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    onAsked?: (id: `apr_${string}`) => void
  ) => client.call(command, input, { project, ...(onAsked && { onAsked }) })
  // Base64 keeps every byte, also those that are no text.
  const content = (bytes: Uint8Array) => ({
    base64: writeBytes(bytes, "base64"),
  })

  return {
    approvals: createApprovalSource(client, project),

    async state() {
      const [capture, engine] = await Promise.all([
        call("capture.status", {}),
        call("engine.status", {}),
      ])
      return { ...capture.data, isStopped: engine.data.stopped }
    },
    async items() {
      return (await call("intercept.list", {})).data
    },
    async item(run, item): Promise<WaitingContent> {
      const { data } = await call("intercept.get", { run, item })
      return {
        bytes: readBytes(data.content.untrusted_content),
        isEditable: data.is_editable,
        isHttp2: data.is_http2,
      }
    },
    async start(port) {
      return (await call("capture.start", { port })).warnings
    },
    async stop() {
      await call("capture.stop", {})
    },
    async set(settings) {
      await call("capture.set", settings)
    },
    async hold(switches, whenOff, skipHosts) {
      await call("intercept.set", {
        switches,
        when_off: whenOff,
        ...(skipHosts && { skip_hosts: [...skipHosts] }),
      })
    },
    async forward(run, items) {
      return (await call("intercept.forward", { run, items: [...items] })).data
    },
    async drop(run, items) {
      return (await call("intercept.drop", { run, items: [...items] })).data
    },
    async edit(run, item, bytes) {
      const input = { run, item, content: content(bytes) }
      return (await call("intercept.edit", input)).data
    },
    async answer(run, item, bytes) {
      const input = { run, item, content: content(bytes) }
      return (await call("intercept.answer", input)).data
    },
    async authority() {
      return (await call("capture.authority", {})).data.authority
    },
    async replaceAuthority(onAsked) {
      const { data } = await call(
        "capture.replace_authority",
        {},
        onAsked
      ).catch(asDenied)
      return data.authority
    },
    async stopAll() {
      return { closed: (await call("traffic.stop", {})).data.closed }
    },
    async resumeAll(onAsked) {
      await call("traffic.resume", {}, onAsked).catch(asDenied)
    },

    watch(hear) {
      let isOver = false
      let stop: (() => void) | undefined
      client
        .watch((notice) => {
          if (!isOver && concernsCapture(notice)) hear()
        })
        .then((stopListening) => {
          stop = stopListening
          if (isOver) stopListening()
        })
        // Without notices the controls still work, and read again after each decision.
        .catch(() => undefined)
      return () => {
        isOver = true
        stop?.()
      }
    },
  }
}

function asDenied(error: unknown): never {
  throw error instanceof EngineError &&
    error.details.code === "approval_invalid"
    ? new ApprovalError("denied", error.details.reason)
    : error
}

function concernsCapture(notice: Notice): boolean {
  if ("state" in notice) return notice.state.state === "ready"
  if (!("event" in notice)) return false
  const { event } = notice
  return (
    event.kind === "missed" ||
    (event.kind === "changed" &&
      (event.topic === "capture" || event.topic === "engine"))
  )
}
