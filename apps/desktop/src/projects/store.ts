/**
 * The state of the projects, which outlives every screen.
 *
 * - The engine decides which project is open. This only repeats what it said last.
 * - When the engine was started again, the project that was open is opened again.
 * - One change runs at a time, and the lists are read again after each.
 * - An answer that a newer reading has overtaken is dropped.
 */
import type { OpenApproval } from "@/approval/source"

import {
  type NamedProject,
  ProjectError,
  type ProjectLists,
  type ProjectsSource,
} from "./source.ts"

/** The changes that a person can start. */
export type ProjectChange =
  | "create"
  | "open"
  | "close"
  | "rename"
  | "duplicate"
  | "archive"
  | "unarchive"
  | "remove"
  | "restore"
  | "erase"

/** Something that went wrong, in words for the person. */
export interface Problem {
  reason: string
  next: string | null
}

/** What the person should know after a change. */
export type ProjectNotice =
  | { kind: "done"; change: ProjectChange; name: string }
  | ({ kind: "failed"; change: ProjectChange; name: string } & Problem)
  | { kind: "warning"; name: string; text: string }
  /** The project was open and is not any more, although nobody here closed it. */
  | { kind: "lost"; name: string }

/** Everything that the screens show. */
export interface ProjectsState {
  /** `offline` and `failed` keep the last lists. */
  phase: "loading" | "ready" | "failed" | "offline"
  /** Why the lists cannot be read. */
  problem: Problem | null
  lists: ProjectLists | null
  open: NamedProject | null
  /** The change that runs now. */
  work: { change: ProjectChange; name: string } | null
  notice: ProjectNotice | null
}

const START: ProjectsState = {
  phase: "loading",
  problem: null,
  lists: null,
  open: null,
  work: null,
  notice: null,
}

/** Reads the words of any failure. */
export function problemOf(error: unknown): Problem {
  return {
    reason: error instanceof Error ? error.message : String(error),
    next: error instanceof ProjectError ? error.next : null,
  }
}

/** Follows and changes the projects of one source. */
export class ProjectsStore {
  /** Where everything is read. */
  readonly source: ProjectsSource
  readonly #listeners = new Set<() => void>()
  #state = START
  readonly #sessions = new Set<() => void>()
  #reading = 0
  #newest: Promise<void> | null = null
  /** Whether the engine may be a new one that has not been asked yet. */
  #isNewEngine = false
  #closing: Promise<void> | null = null
  #stop: (() => void) | null = null

  constructor(source: ProjectsSource) {
    this.source = source
  }

  /** Reads the state. It stays the same object until something changes. */
  readonly get = (): ProjectsState => this.#state

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /**
   * Hears each time that the open project can be used again after the connection was lost. Its
   * screens have to read everything again then, and not before.
   */
  onReturn(listener: () => void): () => void {
    this.#sessions.add(listener)
    return () => this.#sessions.delete(listener)
  }

  /** Starts to follow the source. */
  start(): void {
    this.#stop ??= this.source.watch((news) => {
      if (news.kind !== "offline") {
        this.#isNewEngine ||= news.kind === "connected"
        void this.read()
        return
      }
      this.#reading += 1
      const { reason } = news
      this.#set(
        reason === null
          ? { phase: "loading", problem: null }
          : { phase: "offline", problem: { reason, next: null } }
      )
    })
  }

  /** Stops following the source. */
  dispose(): void {
    this.#stop?.()
    this.#stop = null
    this.#reading += 1
  }

  /** Reads the lists again, and ends when the newest ones are shown. */
  async read(): Promise<void> {
    // A change reads again at its end. Until then the old project could come back for a moment.
    if (this.#state.work) return
    let own = (this.#newest = this.#readOnce())
    await own
    // News that came meanwhile started a newer reading, and only that one is shown.
    while (own !== this.#newest) {
      own = this.#newest
      await own
    }
  }

  async #readOnce(): Promise<void> {
    const reading = (this.#reading += 1)
    try {
      const lists = await this.source.list()
      if (reading !== this.#reading) return
      const { open } = this.#state
      const isNewEngine = this.#isNewEngine
      this.#isNewEngine = false
      if (isNewEngine && open && lists.open === null) {
        this.#set({ phase: "ready", problem: null, lists })
        await this.#openAgain(open)
        return
      }
      const isLost = open !== null && lists.open === null
      this.#set({
        phase: "ready",
        problem: null,
        lists,
        open: lists.open,
        ...(isLost && { notice: { kind: "lost", name: open.name } }),
      })
      if (isNewEngine && lists.open) this.#tellReturn()
    } catch (error) {
      if (reading !== this.#reading) return
      this.#set({ phase: "failed", problem: problemOf(error) })
    }
  }

  /** Ends when no project is being closed any more. */
  async whenClosed(): Promise<void> {
    await this.#closing
  }

  /** Creates a project and opens it. Rejects only when it was not created. */
  async create(name: string): Promise<boolean> {
    const created = await this.#change("create", name, () =>
      this.source.create(name)
    )
    return this.open(created)
  }

  /** Opens a project, after closing the open one. Returns whether it is open now. */
  open(project: NamedProject): Promise<boolean> {
    return this.#attempt("open", project.name, async () => {
      if (this.#state.open?.id === project.id) return []
      await this.#closeOpen()
      const warnings = await this.source.open(project.id)
      this.#set({ open: project })
      return warnings
    })
  }

  /** Closes a project. Returns whether it is closed now. */
  close({ id, name }: NamedProject): Promise<boolean> {
    return this.#attempt("close", name, async () => {
      if (this.#state.open?.id === id) await this.#closeOpen()
    })
  }

  /** Gives a project another name. Rejects when that was refused. */
  async rename({ id }: NamedProject, name: string): Promise<void> {
    await this.#change("rename", name, () => this.source.rename(id, name))
  }

  /** Copies a project. Rejects when that was refused. */
  async duplicate({ id }: NamedProject, name: string): Promise<void> {
    await this.#change("duplicate", name, () => this.source.duplicate(id, name))
  }

  /** Archives, deletes or brings back a project, and closes it first when it is open. */
  move(
    change: "archive" | "unarchive" | "remove" | "restore",
    { id, name }: NamedProject
  ): Promise<boolean> {
    return this.#attempt(change, name, async () => {
      if (this.#state.open?.id === id) await this.#closeOpen()
      await this.source[change](id)
    })
  }

  /** Deletes a project for good after the person's yes. Rejects otherwise. */
  async erase(
    project: NamedProject,
    onAsked: (id: OpenApproval["id"]) => void
  ): Promise<void> {
    await this.#change("erase", project.name, () =>
      this.source.erase(project, onAsked)
    )
  }

  /** Takes the notice away. */
  clearNotice(): void {
    this.#set({ notice: null })
  }

  /** The project stays on screen meanwhile, and goes away only when it cannot be opened. */
  async #openAgain(project: NamedProject): Promise<void> {
    const isOpen = await this.#attempt("open", project.name, () =>
      this.source.open(project.id)
    )
    if (isOpen && this.#state.open?.id === project.id) this.#tellReturn()
  }

  #tellReturn(): void {
    for (const listener of this.#sessions) listener()
  }

  /** Nothing of the old project may stay on screen while the next step runs. */
  async #closeOpen(): Promise<void> {
    const { open } = this.#state
    if (!open) return
    const closing = this.source.close(open.id).then(() => {
      this.#set({ open: null })
    })
    this.#closing = closing.catch(() => undefined)
    await closing
  }

  /** Runs a change whose failure is shown as a notice. */
  async #attempt(
    change: ProjectChange,
    name: string,
    run: () => Promise<unknown>
  ): Promise<boolean> {
    try {
      await this.#change(change, name, run)
      return true
    } catch (error) {
      const problem = problemOf(error)
      this.#set({ notice: { kind: "failed", change, name, ...problem } })
      return false
    }
  }

  async #change<Result>(
    change: ProjectChange,
    name: string,
    run: () => Promise<Result>
  ): Promise<Result> {
    // Every button is off meanwhile. This is for the click that was faster.
    if (this.#state.work) throw new ProjectError("Another change still runs.")
    this.#reading += 1
    this.#set({ work: { change, name }, notice: null })
    let notice: ProjectNotice | null = null
    try {
      const result = await run()
      const text: unknown = Array.isArray(result) ? result[0] : undefined
      notice =
        typeof text === "string"
          ? { kind: "warning", name, text }
          : { kind: "done", change, name }
      return result
    } finally {
      this.#set({ work: null })
      await this.read()
      // Whatever the change itself closed is no surprise.
      if (notice || this.#state.notice?.kind === "lost") this.#set({ notice })
    }
  }

  #set(change: Partial<ProjectsState>): void {
    this.#state = { ...this.#state, ...change }
    for (const listener of this.#listeners) listener()
  }
}
