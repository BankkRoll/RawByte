/**
 * The removal of everything that Rawbyte keeps outside its program files.
 *
 * On Windows the uninstaller does this. macOS and Linux have none, so the app offers it.
 */
import type { ApprovalSource, OpenApproval } from "@/approval/source"

/** The kinds of data, in the order in which they are shown and removed. */
export const REMOVAL_KINDS = [
  "settings",
  "secrets",
  "authority",
  "projects",
] as const

/** Names one kind of data that can be removed by itself. */
export type RemovalKind = (typeof REMOVAL_KINDS)[number]

/** What there is to remove. */
export interface Leftovers {
  hasSettings: boolean
  /** Entries in the keychain, without the key of the certificate authority. */
  secrets: number
  /** Whether there is a certificate authority, its key, or a trust entry for it. */
  hasAuthority: boolean
  /** Projects directly in the folder of Rawbyte, with those that wait to be deleted. */
  projects: number
  /** The full path of that folder. */
  projectsFolder: string
}

/** Finds and removes the data. The engine and the shell of the app stand behind it. */
export interface RemovalSource {
  /**
   * Looks for data and changes nothing.
   *
   * @throws When it cannot look everywhere, so that nobody believes that nothing is there.
   */
  find: () => Promise<Leftovers>
  /** Reads and answers the question that comes before a removal. */
  approvals: ApprovalSource
  /**
   * Asks the person, and then removes these kinds and nothing else.
   *
   * @param onAsked Gets the approval to show while the call waits. It comes again when the data
   *   changed in the meantime.
   * @returns What is there afterwards. Settings do not count when they are deleted at the end.
   * @throws An {@link ApprovalError} of the kind `denied` when the person said no, and another error
   *   when it stopped early.
   */
  remove: (
    kinds: readonly RemovalKind[],
    onAsked: (id: OpenApproval["id"]) => void
  ) => Promise<Leftovers>
}

/** Lists the kinds of which something is there. */
export function presentKinds(found: Leftovers): RemovalKind[] {
  const isPresent: Readonly<Record<RemovalKind, boolean>> = {
    settings: found.hasSettings,
    secrets: found.secrets > 0,
    authority: found.hasAuthority,
    projects: found.projects > 0,
  }
  return REMOVAL_KINDS.filter((kind) => isPresent[kind])
}
