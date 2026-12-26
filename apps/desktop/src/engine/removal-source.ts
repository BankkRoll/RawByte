/** Finds and removes what Rawbyte keeps on this computer, through the engine. */
import {
  type Client,
  type DataFindOutput,
  EngineError,
} from "@rawbyte/protocol"

import { ApprovalError } from "@/approval/source"
import type { Leftovers, RemovalSource } from "@/removal/source"

import { createApprovalSource } from "./approval-source"

/**
 * Connects the removal in the settings to the engine.
 *
 * Settings are only promised here: the app deletes them when it closes, because the engine still
 * uses them until then.
 */
export function createRemovalSource(client: Client): RemovalSource {
  return {
    approvals: createApprovalSource(client),

    async find() {
      return toLeftovers((await client.call("data.find", {})).data)
    },

    async remove(kinds, onAsked) {
      const { data } = await client
        .call("data.remove", { kinds: [...kinds] }, { onAsked })
        .catch((error: unknown) => {
          throw error instanceof EngineError &&
            error.details.code === "approval_invalid"
            ? new ApprovalError("denied", error.details.reason)
            : error
        })
      const left = toLeftovers(data.left)
      return data.settings_on_exit ? { ...left, hasSettings: false } : left
    },
  }
}

const toLeftovers = (found: DataFindOutput): Leftovers => ({
  hasSettings: found.has_settings,
  secrets: found.secrets,
  hasAuthority: found.has_authority,
  projects: found.projects,
  projectsFolder: found.projects_folder,
})
