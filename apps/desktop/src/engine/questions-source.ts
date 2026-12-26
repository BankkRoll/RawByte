/** The questions of one open project that wait for the person, read from the engine. */
import type { Notice, ProjectId } from "@rawbyte/protocol"

import type { Choice } from "@/approval/source"
import type { ProjectQuestions } from "@/projects/questions"

import { createApprovalSource } from "./approval-source"
import type { Caller } from "./project-client"

/** Connects what waits in the project to the engine. */
export function createQuestionsSource(
  client: Caller,
  project: ProjectId
): ProjectQuestions {
  return {
    ...createApprovalSource(client, project),

    async waiting() {
      const { data } = await client.call("approval.list", {}, { project })
      return data.approvals.map(({ id, action, rule }) => {
        const more: Choice[] = []
        if (rule && rule.for_run !== null) more.push("this_run")
        if (rule && rule.until_date !== null) {
          more.push({ project_until: rule.latest_date })
        }
        return { id, sentence: action.sentence, choices: ["once", ...more] }
      })
    },

    watch(changed) {
      let stop: (() => void) | undefined
      let isOver = false
      client
        .watch((notice) => {
          if (!isOver && concernsQuestions(notice)) changed()
        })
        .then((end) => {
          stop = end
          if (isOver) end()
        })
        // Without notices a question still ends by itself, as a no.
        .catch(() => undefined)
      return () => {
        isOver = true
        stop?.()
      }
    },
  }
}

function concernsQuestions(notice: Notice): boolean {
  if ("state" in notice) return notice.state.state === "ready"
  if (!("event" in notice)) return false
  const { event } = notice
  return (
    event.kind === "missed" ||
    (event.kind === "changed" && event.topic === "approvals")
  )
}
