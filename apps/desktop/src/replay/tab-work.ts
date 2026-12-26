/**
 * The work on one request: its draft, its versions, and what is being sent.
 *
 * Responsibilities: store every change of the draft soon, never overwrite a draft of another window,
 * ask what would be sent after each change, and show no answer that belongs to an earlier draft.
 */
import {
  type Branch,
  type BranchId,
  type Check,
  type Draft,
  DraftConflict,
  type ReplaySource,
  type Run,
  type SendEvent,
  SendRefused,
  type Sent,
  type Tab,
  type TabId,
  type Version,
  type VersionId,
} from "./source"
import type { OpenApproval } from "@/approval/source"

/** Time without a change before a draft is stored, in milliseconds. */
const SAVE_DELAY = 250
/** Time without a change before the engine is asked what would be sent, in milliseconds. */
const CHECK_DELAY = 200
/** Longest time between two edits of one field that are undone together, in milliseconds. */
const MERGE_TIME = 1_000
const MOST_UNDO_STEPS = 200
/** Most bytes of earlier messages that are kept for undo. */
const MOST_UNDO_BYTES = 134_217_728

/** Whether the draft is safe on disk. */
export type SaveState =
  | { status: "saved" | "waiting" | "saving" }
  | { status: "failed"; reason: string; isConflict: boolean }

/** What is known about what would be sent. */
export type CheckState = {
  /** The latest answer for exactly this draft. */
  value: Check | null
  error: string | null
  isLoading: boolean
}

/** A send that is running. */
export type RunState = {
  approval: OpenApproval | null
  sent: Sent | null
  received: number
  url: string | null
  isCancelling: boolean
}

/** Why the last attempt sent nothing. */
export type Refusal = { kind: SendRefused["kind"] | "failed"; reason: string }

/** Everything about one request. */
export type TabState = {
  status: "loading" | "ready" | "failed"
  error: string | null
  draft: Draft | null
  /** The version that the draft continues. */
  base: VersionId | null
  save: SaveState
  canUndo: boolean
  canRedo: boolean
  /** Counts changes of the message that were made from outside its text field. */
  messageRevision: number
  versions: readonly Version[]
  branches: ReadonlyMap<BranchId, Branch>
  versionsError: string | null
  hasAllVersions: boolean
  /** The version that is shown instead of the draft, with what was written for it. */
  shown: { id: VersionId; draft: Draft | null; error: string | null } | null
  check: CheckState
  run: RunState | null
  refusal: Refusal | null
}

/** Names edits of one field, so that they are undone together. */
export type EditName = string | null

type Work = { draft: Draft; base: VersionId | null }

const messageOf = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

const NO_CHECK: CheckState = { value: null, error: null, isLoading: false }

/** Holds the work on one request. */
export class TabWork {
  readonly id: TabId
  readonly #source: ReplaySource
  readonly #listeners = new Set<() => void>()
  readonly #onTab: (tab: Tab) => void
  readonly #closing = new AbortController()
  readonly #done: Work[] = []
  readonly #undone: Work[] = []
  #state: TabState = {
    status: "loading",
    error: null,
    draft: null,
    base: null,
    save: { status: "saved" },
    canUndo: false,
    canRedo: false,
    messageRevision: 0,
    versions: [],
    branches: new Map(),
    versionsError: null,
    hasAllVersions: false,
    shown: null,
    check: NO_CHECK,
    run: null,
    refusal: null,
  }
  #revision = 0
  #merge: { name: string; time: number } | null = null
  #saveTimer: ReturnType<typeof setTimeout> | undefined
  #saving: Promise<void> | null = null
  #checkTimer: ReturnType<typeof setTimeout> | undefined
  #checking: AbortController | null = null
  #run: Run<unknown> | null = null
  #reading: Promise<void> | null = null

  /**
   * @param onTab Hears the tab after each save, because its method and path follow the draft.
   */
  constructor(source: ReplaySource, id: TabId, onTab: (tab: Tab) => void) {
    this.#source = source
    this.id = id
    this.#onTab = onTab
    void this.load()
    void this.readVersions()
  }

  /** Reads the current state. It is the same object until something changes. */
  readonly get = (): TabState => this.#state

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }

  /** Reads the stored draft. */
  async load(): Promise<void> {
    this.#set({ status: "loading", error: null })
    try {
      const stored = await this.#source.readDraft(this.id, this.#closing.signal)
      this.#revision = stored.revision
      this.#done.length = 0
      this.#undone.length = 0
      this.#set({
        status: "ready",
        draft: stored.draft,
        base: stored.base,
        save: { status: "saved" },
        messageRevision: this.#state.messageRevision + 1,
      })
      this.#checkSoon(0)
    } catch (error) {
      if (this.#closing.signal.aborted) return
      this.#set({ status: "failed", error: messageOf(error) })
    }
  }

  /** Reads the versions that are not known yet. */
  readVersions(): Promise<void> {
    this.#reading ??= this.#readVersions().finally(() => {
      this.#reading = null
    })
    return this.#reading
  }

  async #readVersions(): Promise<void> {
    const { signal } = this.#closing
    this.#set({ versionsError: null })
    try {
      let cursor: string | null = null
      do {
        const page: Awaited<ReturnType<ReplaySource["versions"]>> =
          await this.#source.versions(this.id, cursor, signal)
        this.#addVersions(page.versions, page.branches)
        cursor = page.next_cursor
      } while (cursor !== null)
      this.#set({ hasAllVersions: true })
    } catch (error) {
      if (!signal.aborted) this.#set({ versionsError: messageOf(error) })
    }
  }

  #addVersions(
    versions: readonly Version[],
    branches: readonly Branch[]
  ): void {
    const all = new Map(this.#state.versions.map((old) => [old.id, old]))
    for (const version of versions) all.set(version.id, version)
    const names = new Map(this.#state.branches)
    for (const branch of branches) names.set(branch.id, branch)
    this.#set({
      versions: [...all.values()].sort((a, b) => a.number - b.number),
      branches: names,
    })
  }

  /**
   * Changes the draft.
   *
   * @param name Edits with the same name that follow each other quickly are undone together.
   * @param isOwn Whether the change comes from the text field of the message itself.
   */
  change(change: Partial<Draft>, name: EditName = null, isOwn = false): void {
    const { draft, base } = this.#state
    if (!draft) return
    this.#remember({ draft, base }, name)
    this.#apply({ draft: { ...draft, ...change }, base }, !isOwn)
  }

  /** Continues from a version: its request becomes the draft. Undo brings the old draft back. */
  restore(id: VersionId, version: Draft): void {
    const { draft, base } = this.#state
    if (!draft) return
    this.#remember({ draft, base }, null)
    this.#apply({ draft: version, base: id }, true)
    this.show(null)
  }

  undo(): void {
    this.#step(this.#done, this.#undone)
  }

  redo(): void {
    this.#step(this.#undone, this.#done)
  }

  #step(from: Work[], to: Work[]): void {
    const { draft, base } = this.#state
    const work = from.pop()
    if (!work || !draft) return
    to.push({ draft, base })
    this.#merge = null
    this.#apply(work, true)
  }

  #remember(work: Work, name: EditName): void {
    this.#undone.length = 0
    const time = Date.now()
    const isSame =
      name !== null &&
      this.#merge?.name === name &&
      time - this.#merge.time < MERGE_TIME
    this.#merge = name === null ? null : { name, time }
    if (isSame) return
    this.#done.push(work)
    const messages = new Set(this.#done.map(({ draft }) => draft.message))
    let bytes = [...messages].reduce((sum, { length }) => sum + length, 0)
    while (
      this.#done.length > MOST_UNDO_STEPS ||
      (bytes > MOST_UNDO_BYTES && this.#done.length > 1)
    ) {
      const dropped = this.#done.shift()
      const isUsed = this.#done.some(
        ({ draft }) => draft.message === dropped?.draft.message
      )
      if (dropped && !isUsed) bytes -= dropped.draft.message.length
    }
  }

  #apply({ draft, base }: Work, isOutside: boolean): void {
    const { save, messageRevision } = this.#state
    this.#set({
      draft,
      base,
      refusal: null,
      canUndo: this.#done.length > 0,
      canRedo: this.#undone.length > 0,
      messageRevision: messageRevision + (isOutside ? 1 : 0),
      // A conflict is only solved by a person, who has to choose one of the two drafts.
      save:
        save.status === "failed" && save.isConflict
          ? save
          : { status: "waiting" },
    })
    this.#saveSoon()
    this.#checkSoon(CHECK_DELAY)
  }

  #saveSoon(): void {
    clearTimeout(this.#saveTimer)
    this.#saveTimer = setTimeout(() => void this.flush(), SAVE_DELAY)
  }

  /** Stores the draft now, and again when it changes on the way. */
  async flush(): Promise<void> {
    clearTimeout(this.#saveTimer)
    this.#saving ??= this.#save().finally(() => {
      this.#saving = null
    })
    await this.#saving
  }

  async #save(): Promise<void> {
    for (;;) {
      const { draft, base, save } = this.#state
      const isDone =
        save.status === "saved" ||
        save.status === "saving" ||
        (save.status === "failed" && save.isConflict)
      if (!draft || isDone) return
      this.#set({ save: { status: "saving" } })
      try {
        const { tab, revision } = await this.#source.saveDraft(
          this.id,
          draft,
          base,
          this.#revision
        )
        this.#revision = revision
        if (!this.#closing.signal.aborted) this.#onTab(tab)
      } catch (error) {
        this.#set({
          save: {
            status: "failed",
            reason: messageOf(error),
            isConflict: error instanceof DraftConflict,
          },
        })
        return
      }
      if (this.#state.draft === draft && this.#state.base === base) {
        this.#set({ save: { status: "saved" } })
        return
      }
      this.#set({ save: { status: "waiting" } })
    }
  }

  /** Tries again to store the draft. */
  retrySave(): void {
    this.#set({ save: { status: "waiting" } })
    void this.flush()
  }

  /** Solves a conflict: keeps this draft over the one of the other window, or takes that one. */
  async settle(keep: "this" | "other"): Promise<void> {
    if (keep === "other") {
      await this.load()
      return
    }
    try {
      const stored = await this.#source.readDraft(this.id, this.#closing.signal)
      this.#revision = stored.revision
      this.retrySave()
    } catch (error) {
      this.#set({
        save: { status: "failed", reason: messageOf(error), isConflict: true },
      })
    }
  }

  /** Shows a version, or the draft again. */
  show(id: VersionId | null): void {
    if (id === null) {
      if (this.#state.shown === null) return
      this.#set({ shown: null })
      this.#checkSoon(0)
      return
    }
    this.#set({ shown: { id, draft: null, error: null } })
    this.#checkSoon(0)
    this.#source
      .readVersion(id, this.#closing.signal)
      .then(
        (draft) => ({ id, draft, error: null }),
        (error: unknown) => ({ id, draft: null, error: messageOf(error) })
      )
      .then((shown) => {
        if (this.#state.shown?.id !== id) return
        this.#set({ shown })
        this.#checkSoon(0)
      })
      .catch(() => undefined)
  }

  /** The request that is on screen, which is the one that Send sends. */
  current(): Draft | null {
    const { shown, draft } = this.#state
    return shown ? shown.draft : draft
  }

  /** Asks again what would be sent, as after a change of the scope. */
  recheck(): void {
    this.#checkSoon(0)
  }

  #checkSoon(delay: number): void {
    clearTimeout(this.#checkTimer)
    this.#checking?.abort()
    this.#set({ check: { value: null, error: null, isLoading: true } })
    this.#checkTimer = setTimeout(() => void this.#check(), delay)
  }

  async #check(): Promise<void> {
    const draft = this.current()
    if (!draft) {
      this.#set({ check: NO_CHECK })
      return
    }
    const checking = new AbortController()
    this.#checking = checking
    try {
      const value = await this.#source.check(draft, checking.signal)
      if (checking.signal.aborted) return
      this.#set({ check: { value, error: null, isLoading: false } })
    } catch (error) {
      if (checking.signal.aborted) return
      this.#set({
        check: { value: null, error: messageOf(error), isLoading: false },
      })
    }
  }

  /** Sends what is on screen. The draft and an opened version stay as they are. */
  async send(): Promise<void> {
    const { shown, base, run } = this.#state
    const draft = this.current()
    if (!draft || run) return
    const running = this.#source.send(
      this.id,
      draft,
      shown ? shown.id : base,
      (event) => this.#hear(event)
    )
    this.#run = running
    this.#set({
      refusal: null,
      run: {
        approval: null,
        sent: null,
        received: 0,
        url: null,
        isCancelling: false,
      },
    })
    try {
      const { version, branch } = await running.done
      this.#addVersions([version], [branch])
      if (this.#state.shown?.id === shown?.id && shown) this.show(version.id)
      else if (!shown) this.#follow(version.id, draft)
      this.#set({ run: null })
    } catch (error) {
      this.#set({
        run: null,
        refusal: {
          kind: error instanceof SendRefused ? error.kind : "failed",
          reason: messageOf(error),
        },
      })
    }
    this.#run = null
  }

  /** Makes a version the one that the draft continues, without a step for undo. */
  #follow(id: VersionId, sent: Draft): void {
    this.#set({ base: id })
    // Undo behind a send must not lead back to an older version.
    for (const work of [...this.#done, ...this.#undone]) {
      if (work.draft === sent) work.base = id
    }
    const { save } = this.#state
    if (save.status !== "failed" || !save.isConflict) {
      this.#set({ save: { status: "waiting" } })
    }
    this.#saveSoon()
  }

  #hear(event: SendEvent): void {
    const { run } = this.#state
    if (!run) return
    this.#set({
      run:
        event.kind === "asks"
          ? { ...run, approval: event.approval }
          : {
              ...run,
              approval: null,
              sent: event.sent,
              received: event.received,
              url: event.url,
            },
    })
  }

  /** Stops the send. What had left is known when it ends. */
  cancel(): void {
    const { run } = this.#state
    if (!run || !this.#run) return
    this.#set({ run: { ...run, isCancelling: true } })
    this.#run.cancel()
  }

  /** Puts the result of a group into the list. */
  addVersion(version: Version): void {
    this.#addVersions([version], [])
    this.#set({ base: version.id })
    void this.readVersions()
  }

  async nameVersion(id: VersionId, name: string | null): Promise<void> {
    this.#addVersions([await this.#source.nameVersion(id, name)], [])
  }

  async nameBranch(id: BranchId, name: string): Promise<void> {
    this.#addVersions([], [await this.#source.nameBranch(id, name)])
  }

  /** Stores what is open and stops everything else. */
  dispose(): void {
    void this.flush()
    clearTimeout(this.#checkTimer)
    this.#checking?.abort()
    this.#closing.abort()
  }

  #set(change: Partial<TabState>): void {
    this.#state = { ...this.#state, ...change }
    for (const listener of this.#listeners) listener()
  }
}
