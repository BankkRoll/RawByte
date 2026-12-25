import { ApprovalError } from "@/approval/source"
import type { Leftovers, RemovalKind, RemovalSource } from "@/removal/source"

import { createMemoryApprovals } from "../approval/memory-approvals"
import { removalApproval } from "../approval/samples"

/** Made-up data that can be removed, for the lab and the browser suite. */
export type MemoryRemoval = RemovalSource & {
  /** Every request to remove something, in order. */
  readonly requests: (readonly RemovalKind[])[]
  /** What the next call does wrong: it stops, or it leaves the projects there. */
  fault: "find" | "remove" | "keeps_projects" | null
}

/** Creates data of every kind. */
export function createMemoryRemoval(): MemoryRemoval {
  let found: Leftovers = {
    hasSettings: true,
    secrets: 3,
    hasAuthority: true,
    projects: 2,
    projectsFolder:
      "/home/maximiliana-konstantina-hohenstein-of-the-long-account-name/Rawbyte",
  }
  let settle: ((isAllowed: boolean) => void) | null = null
  let questions = 0
  const approvals = createMemoryApprovals((_, { choice }) =>
    settle?.(choice !== "deny")
  )
  const source: MemoryRemoval = {
    approvals,
    requests: [],
    fault: null,
    find: () =>
      source.fault === "find"
        ? Promise.reject(new Error("cannot look"))
        : Promise.resolve(found),
    remove: async (kinds, onAsked) => {
      questions += 1
      const sample = removalApproval(questions, kinds)
      approvals.add(sample)
      const isAllowed = await new Promise<boolean>((resolve) => {
        settle = resolve
        onAsked(sample.approval.id)
      })
      if (!isAllowed) throw new ApprovalError("denied", "You said no.")
      source.requests.push(kinds)
      if (source.fault === "remove") {
        throw new Error("stopped")
      }
      const keeps = source.fault === "keeps_projects"
      found = {
        ...found,
        hasSettings: found.hasSettings && !kinds.includes("settings"),
        secrets: kinds.includes("secrets") ? 0 : found.secrets,
        hasAuthority: found.hasAuthority && !kinds.includes("authority"),
        projects: kinds.includes("projects") && !keeps ? 0 : found.projects,
      }
      return found
    },
  }
  return source
}
