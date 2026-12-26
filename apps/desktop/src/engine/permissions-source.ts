/** Standing permissions and the latest answers of one project, read from the engine. */
import type { Commands, Notice, ProjectId } from "@rawbyte/protocol"

import type { PermissionsSource } from "@/permissions/source"

import type { Caller } from "./project-client"

/** Answers that the page shows. */
const MAX_ANSWERS = 50

type Rule = Commands["rule.list_allowed"]["output"]["rules"][number]

/** Connects the Permissions page to the engine. The engine knows no outside clients yet. */
export function createPermissionsSource(
  client: Caller,
  project: ProjectId
): PermissionsSource {
  return {
    async rules() {
      const { data } = await client.call("rule.list_allowed", {}, { project })
      return data.rules.map((rule) => ({
        id: rule.id,
        words: rule.words,
        holder: { untrusted_content: holderOf(rule.holder) },
        targets: rule.targets,
        created: rule.created,
        // The time is only the latest end, and the run usually ends sooner.
        ends: rule.run === null ? rule.until : null,
        uses: rule.used,
        max_uses: rule.limit,
      }))
    },

    async endRule(id) {
      const rule = id as Rule["id"]
      await client.call("rule.end_allowed", { rule }, { project })
    },

    async endAllRules() {
      await client.call("rule.end_all_allowed", {}, { project })
    },

    async answers() {
      const input = { asked: true, limit: MAX_ANSWERS }
      const { data } = await client.call("activity.search", input, { project })
      return data.entries.flatMap((entry) =>
        entry.answered === null
          ? []
          : {
              id: String(entry.sequence),
              time: entry.time,
              requester: { untrusted_content: authorOf(entry.actor) },
              sentence: entry.summary,
              answer: entry.answered,
            }
      )
    },

    clients: null,

    watch(changed) {
      let stop: (() => void) | undefined
      let isOver = false
      const hear = (notice: Notice) => {
        if (isOver) return
        if ("state" in notice) {
          if (notice.state.state === "ready") changed()
          return
        }
        if (!("event" in notice)) return
        const { event } = notice
        if (
          event.kind === "missed" ||
          (event.kind === "changed" &&
            (event.topic === "rules" || event.topic === "approvals"))
        ) {
          changed()
        }
      }
      client
        .watch(hear)
        .then((end) => {
          if (isOver) end()
          else stop = end
        })
        // Without notices the page still works. It then reads again only when it is opened.
        .catch(() => undefined)
      return () => {
        isOver = true
        stop?.()
      }
    },
  }
}

function holderOf(holder: Rule["holder"]): string {
  switch (holder.kind) {
    case "agent":
      return "Rawbyte agent"
    case "mcp_client":
      return holder.client
    case "script":
    case "pack":
      return holder.name
  }
}

/** The person's own actions are asked too, such as a wider scope. */
function authorOf({ kind, name }: { kind: string; name: string | null }) {
  if (kind === "user") return "You"
  return kind === "agent" ? "Rawbyte agent" : (name ?? kind)
}
