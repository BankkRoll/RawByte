/** Puts versions in the order of a tree: a branch stands below the version where it begins. */
import type { Branch, BranchId, Version, VersionId } from "./source"

/** One row of the tree. */
export type VersionRow = {
  version: Version
  /** Number of branches that this one is nested in. */
  depth: number
  /** Whether the row is the first one of its branch. */
  startsBranch: boolean
  /** Branches that begin here. */
  branches: number
  /** Whether those branches are hidden. */
  isCollapsed: boolean
  /** Place among the versions of the branch, counted from one. */
  place: number
  /** Versions of the branch. */
  count: number
}

/**
 * Lists the rows, oldest first.
 *
 * @param versions Versions in the order of sending. A parent stands before its children.
 * @param collapsed Versions whose branches are hidden.
 */
export function rowsOf(
  versions: readonly Version[],
  collapsed: ReadonlySet<VersionId>
): VersionRow[] {
  const members = new Map<BranchId, Version[]>()
  for (const version of versions) {
    const list = members.get(version.branch)
    if (list) list.push(version)
    else members.set(version.branch, [version])
  }
  const known = new Set(versions.map(({ id }) => id))
  const begins = new Map<VersionId | null, BranchId[]>()
  for (const [branch, [first]] of members) {
    const parent = first?.parent ?? null
    // A branch whose start is not loaded still has to be shown.
    const at = parent !== null && known.has(parent) ? parent : null
    const list = begins.get(at)
    if (list) list.push(branch)
    else begins.set(at, [branch])
  }

  const rows: VersionRow[] = []
  // A list instead of recursion, because a branch of a branch can be thousands of levels deep.
  const open = (begins.get(null) ?? [])
    .toReversed()
    .map((branch) => ({ branch, depth: 0, next: 0 }))
  for (let top = open.at(-1); top !== undefined; top = open.at(-1)) {
    const list = members.get(top.branch) ?? []
    const version = list[top.next]
    if (!version) {
      open.pop()
      continue
    }
    const branches = begins.get(version.id) ?? []
    const isCollapsed = collapsed.has(version.id)
    rows.push({
      version,
      depth: top.depth,
      startsBranch: top.next === 0,
      branches: branches.length,
      isCollapsed,
      place: top.next + 1,
      count: list.length,
    })
    top.next += 1
    if (isCollapsed) continue
    for (const branch of branches.toReversed()) {
      open.push({ branch, depth: top.depth + 1, next: 0 })
    }
  }
  return rows
}

/** The name of a branch, or its identifier while the name is not loaded. */
export function branchName(
  branches: ReadonlyMap<BranchId, Branch>,
  id: BranchId
): string {
  return branches.get(id)?.name ?? id
}
