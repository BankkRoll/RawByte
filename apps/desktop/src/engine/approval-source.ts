/** Questions to the person, read from the engine and answered there. */
import {
  type ApprovalId,
  EngineError,
  type ProjectId,
  type TextPart,
} from "@rawbyte/protocol"

import {
  ApprovalError,
  type ApprovalSource,
  type Part,
} from "@/approval/source"

import type { Caller } from "./project-client"

/**
 * Reads and answers questions.
 *
 * @param project - The project that the question belongs to. Leave it out for a question about the
 *   app itself, such as removing its data.
 * @example
 * const approvals = createApprovalSource(client, project)
 * await client.call("scope.set", scope, { project, onAsked: (id) => show(id, approvals) })
 */
export function createApprovalSource(
  client: Caller,
  project?: ProjectId
): ApprovalSource {
  const options = project === undefined ? {} : { project }
  return {
    async question(id, choice) {
      const input = { id: id as ApprovalId, choice }
      const { data } = await client
        .call("approval.question", input, options)
        .catch(translate)
      return {
        ...data,
        facts: data.facts.map(toFact),
        contents: data.contents.map(toFact),
        changes: data.changes.map(({ label, before, after, opens }) => ({
          label,
          before: before?.map(toPart) ?? null,
          after: after?.map(toPart) ?? null,
          opens: opens?.map(toPart) ?? null,
        })),
      }
    },

    async answer(id, answer) {
      const input = { ...answer, id: id as ApprovalId }
      await client.call("approval.answer", input, options).catch(translate)
    },
  }
}

const toFact = ({ label, value }: { label: string; value: TextPart[] }) => ({
  label,
  value: value.map(toPart),
})

const toPart = ({ kind, text }: TextPart): Part => ({
  kind,
  text: String(text),
})

function translate(error: unknown): never {
  if (!(error instanceof EngineError)) throw error
  const { code, reason } = error.details
  const kind =
    code === "conflict"
      ? "changed"
      : code === "approval_invalid"
        ? "ended"
        : "failed"
  throw new ApprovalError(kind, reason)
}
