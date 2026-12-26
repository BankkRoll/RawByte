/** The projects on this computer, and what a person can do with them. */
import type { ProjectId } from "@rawbyte/protocol"

import type { ApprovalSource, OpenApproval, Time } from "@/approval/source"

export type { ProjectId }

/** The open project, or a new one. */
export interface NamedProject {
  id: ProjectId
  name: string
}

/** A project in a list. */
export interface ListedProject extends NamedProject {
  created: Time
  archived: Time | null
}

/** A folder with a project that cannot be used. */
export interface UnusableProject {
  folder: string
  reason: string
  /** What a person can do about it. */
  next: string | null
}

/** Everything there is. */
export interface ProjectLists {
  /** Projects that are not deleted, newest first. Archived ones are among them. */
  present: readonly ListedProject[]
  deleted: readonly ListedProject[]
  unusable: readonly UnusableProject[]
  /** At most one project is open. It is missing in `present` when its folder is gone. */
  open: NamedProject | null
}

/** More about the open project. */
export interface ProjectSummary {
  exchanges: number
  /** Whether requests to targets are stopped. */
  isStopped: boolean
  /** The activity record: whether it is complete, or why nobody can tell. */
  record: "checking" | "intact" | "altered" | "unreadable"
}

/** What a source tells without being asked. */
export type ProjectNews =
  | { kind: "changed" }
  /** The engine can be used now. After a crash it is another one, which has no project open. */
  | { kind: "connected" }
  /** Nothing can be read or done for now. The reason is missing while it tries to connect. */
  | { kind: "offline"; reason: string | null }

/** Reads and changes the projects. Every call can fail with a {@link ProjectError}. */
export interface ProjectsSource {
  list: () => Promise<ProjectLists>
  /** Reads more about a project, which must be open. */
  summary: (id: ProjectId) => Promise<ProjectSummary>
  /** Creates an empty project without opening it. */
  create: (name: string) => Promise<NamedProject>
  /** Opens a project while none is open. Returns what the person should know about it. */
  open: (id: ProjectId) => Promise<readonly string[]>
  /** Stops the work in the open project and closes it. */
  close: (id: ProjectId) => Promise<void>
  rename: (id: ProjectId, name: string) => Promise<void>
  /** Copies a project. Returns what the person should know about the copy. */
  duplicate: (id: ProjectId, name: string) => Promise<readonly string[]>
  archive: (id: ProjectId) => Promise<void>
  unarchive: (id: ProjectId) => Promise<void>
  /** Moves a closed project to the deleted ones. */
  remove: (id: ProjectId) => Promise<void>
  restore: (id: ProjectId) => Promise<void>
  /**
   * Deletes a deleted project for good.
   *
   * @param project The name is the one that the person typed.
   * @param onAsked Hears which question the person has to answer first.
   */
  erase: (
    project: NamedProject,
    onAsked: (id: OpenApproval["id"]) => void
  ) => Promise<void>
  /** Where the question about deleting for good is read and answered. */
  approvals: ApprovalSource
  /** Hears news until the returned function is called. The first ones come by themselves. */
  watch: (hear: (news: ProjectNews) => void) => () => void
}

/** Why something was not done, in words for the person. */
export class ProjectError extends Error {
  override readonly name = "ProjectError"
  /** What the person can do. */
  readonly next: string | null
  /** Whether the person said no, or did not answer in time. */
  readonly isDenied: boolean

  constructor(reason: string, next: string | null = null, isDenied = false) {
    super(reason)
    this.next = next
    this.isDenied = isDenied
  }
}
