import {
  type ListedProject,
  ProjectError,
  type ProjectId,
  type ProjectLists,
  type ProjectNews,
  type ProjectsSource,
} from "@/projects/source"

import { createMemoryApprovals } from "../approval/memory-approvals"
import { eraseApproval } from "../approval/samples"

/** The first made-up projects. The first one is open at the start. */
export const LAB_PROJECTS = ["Sample shop", "Accounts \u202Eteser"] as const

/** Made-up projects, for the lab and the browser suite. */
export type MemoryProjects = ProjectsSource & {
  /** The project that is open at the start. */
  readonly firstId: ProjectId | null
  /** Every change that went through, such as `open Sample shop`. */
  readonly changes: string[]
  /** Makes each following call of this kind fail with these words. */
  fail: (
    call: keyof ProjectsSource,
    problem: { reason: string; next: string | null } | null
  ) => void
  /** Makes calls wait until the returned function is called. */
  hold: () => () => void
  /** Removes the folder of the open project, as another program could. */
  loseFolder: () => void
  /** Acts as an engine that crashed and was started again. */
  restart: () => void
  tell: (news: ProjectNews) => void
}

const DAY = 86_400_000

/** Creates two projects that can be opened, an archived, a deleted and two unusable ones. */
export function createMemoryProjects({
  isEmpty = false,
  isOpen = true,
}: {
  isEmpty?: boolean
  isOpen?: boolean
} = {}): MemoryProjects {
  let last = 0
  const make = (name: string, more: Partial<ListedProject> = {}) => {
    last += 1
    const id: ProjectId = `prj_${String(last).padStart(32, "0")}`
    return {
      id,
      name,
      created: Date.now() - last * DAY,
      archived: null,
      ...more,
    }
  }
  let present: ListedProject[] = isEmpty
    ? []
    : [
        ...LAB_PROJECTS.map((name) => make(name)),
        make("Last year", { archived: Date.now() - DAY }),
      ]
  let deleted: ListedProject[] = isEmpty ? [] : [make("Old tests")]
  const unusable: ProjectLists["unusable"] = isEmpty
    ? []
    : [
        {
          folder: "From the new laptop",
          reason:
            "This project uses format 9, but this version supports up to 1.",
          next: "Update Rawbyte. The project was not changed.",
        },
        {
          folder: "broken",
          reason: "The project is damaged: the manifest is not readable.",
          next: "Keep its folder, and use a copy or a backup of the project if there is one.",
        },
      ]
  let open: ProjectId | null = isOpen ? (present[0]?.id ?? null) : null
  const firstId = present[0]?.id ?? null
  let openName = present[0]?.name ?? ""
  let held: Promise<void> | null = null
  const faults = new Map<string, { reason: string; next: string | null }>()
  const listeners = new Set<(news: ProjectNews) => void>()
  const changes: string[] = []
  let settle: ((isAllowed: boolean) => void) | null = null
  const approvals = createMemoryApprovals((_, { choice }) =>
    settle?.(choice !== "deny")
  )

  const turn = async (call: keyof ProjectsSource) => {
    await (held ?? Promise.resolve())
    const fault = faults.get(call)
    if (fault) throw new ProjectError(fault.reason, fault.next)
  }
  const find = (list: readonly ListedProject[], id: ProjectId) => {
    const found = list.find((project) => project.id === id)
    if (!found) throw new ProjectError("There is no such project.")
    return found
  }
  const change = (id: ProjectId, next: Partial<ListedProject>) => {
    present = present.map((project) =>
      project.id === id ? { ...project, ...next } : project
    )
  }
  const tell = (news: ProjectNews) => listeners.forEach((hear) => hear(news))

  return {
    approvals,
    firstId,
    changes,
    fail: (call, problem) => {
      if (problem) faults.set(call, problem)
      else faults.delete(call)
    },
    hold: () => {
      let release: () => void = () => undefined
      held = new Promise((resolve) => (release = resolve))
      return () => {
        held = null
        release()
      }
    },
    loseFolder: () => {
      present = present.filter(({ id }) => id !== open)
    },
    restart: () => {
      open = null
      tell({ kind: "offline", reason: null })
      tell({ kind: "connected" })
    },
    tell,

    async list() {
      await turn("list")
      return {
        present,
        deleted,
        unusable,
        open: open === null ? null : { id: open, name: openName },
      }
    },
    async summary() {
      await turn("summary")
      return { exchanges: 1_234, isStopped: false, record: "intact" }
    },
    async create(name) {
      await turn("create")
      const project = make(name, { created: Date.now() })
      present = [project, ...present]
      changes.push(`create ${name}`)
      return { id: project.id, name }
    },
    async open(id) {
      await turn("open")
      const { name } = find(present, id)
      open = id
      openName = name
      changes.push(`open ${name}`)
      return []
    },
    async close() {
      await turn("close")
      open = null
      changes.push(`close ${openName}`)
    },
    async rename(id, name) {
      await turn("rename")
      change(id, { name })
      if (open === id) openName = name
      changes.push(`rename ${name}`)
    },
    async duplicate(id, name) {
      await turn("duplicate")
      find(present, id)
      present = [make(name, { created: Date.now() }), ...present]
      changes.push(`duplicate ${name}`)
      return []
    },
    async archive(id) {
      await turn("archive")
      change(id, { archived: Date.now() })
      changes.push(`archive ${find(present, id).name}`)
    },
    async unarchive(id) {
      await turn("unarchive")
      change(id, { archived: null })
      changes.push(`unarchive ${find(present, id).name}`)
    },
    async remove(id) {
      await turn("remove")
      const project = find(present, id)
      present = present.filter((other) => other !== project)
      deleted = [{ ...project, archived: null }, ...deleted]
      changes.push(`remove ${project.name}`)
    },
    async restore(id) {
      await turn("restore")
      const project = find(deleted, id)
      deleted = deleted.filter((other) => other !== project)
      present = [project, ...present]
      changes.push(`restore ${project.name}`)
    },
    async erase({ id, name }, onAsked) {
      await turn("erase")
      if (find(deleted, id).name !== name) {
        throw new ProjectError(
          "The name does not match the project.",
          "Type the exact name of the project."
        )
      }
      last += 1
      const sample = eraseApproval(last, name)
      approvals.add(sample)
      const isAllowed = await new Promise<boolean>((resolve) => {
        settle = resolve
        onAsked(sample.approval.id)
      })
      if (!isAllowed) throw new ProjectError("You said no.", null, true)
      deleted = deleted.filter((project) => project.id !== id)
      changes.push(`erase ${name}`)
    },
    watch(hear) {
      listeners.add(hear)
      hear({ kind: "connected" })
      return () => listeners.delete(hear)
    },
  }
}
