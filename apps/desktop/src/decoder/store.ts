/**
 * The work in the Decoder: the input, the steps, their results and what can be undone.
 *
 * Responsibilities: run the chain after each change, stop runs that nobody waits for, show no result
 * of an earlier state as a current one, and keep keys away from everything that is stored or shown.
 */
import type {
  Argument,
  ChainContent,
  DecoderSource,
  RunRequest,
  SavedStep,
  StepResult,
  Transform,
} from "./source"
import {
  keyPlace,
  type Library,
  libraryOf,
  moveStep,
  openedSteps,
  problemOf,
  requestOf,
  reverseSteps,
  savedSteps,
  type Step,
  type StepProblem,
} from "./steps"

/** Time without a change before the chain runs, in milliseconds. */
const RUN_DELAY = 120
/** Longest time between two edits of one field that are undone together, in milliseconds. */
const MERGE_TIME = 1_000
const MOST_UNDO_STEPS = 200
/** Most bytes of earlier inputs that are kept for undo. */
const MOST_UNDO_BYTES = 134_217_728
const HIDDEN_KEY = "\u2022\u2022\u2022\u2022"

/** The saved version that the steps came from. */
export type Origin = {
  id: string
  name: string
  version: number
  /** The steps as they were stored, to tell whether something changed. */
  steps: readonly SavedStep[]
}

/** What undo brings back. */
type Work = {
  input: Uint8Array
  steps: readonly Step[]
  origin: Origin | null
}

/** What is known about the result of a step. */
export type StepState =
  | { status: "off" | "running" | "waiting" }
  | { status: "done"; result: StepResult }
  | { status: "failed"; reason: string }
  | { status: "blocked"; problem: StepProblem }

/** What went wrong with a whole run. */
export type RunError =
  | { kind: "failed"; reason: string }
  | { kind: "tooLarge" }
  | { kind: "tooManySteps" }

/** Everything that the screen draws. */
export type DecoderState = Work & {
  /** Null while the engine has not listed its transforms. */
  library: Library | null
  transforms: readonly Transform[]
  listError: string | null
  /** The state of each step, in the order of the steps. */
  results: readonly StepState[]
  runError: RunError | null
  isRunning: boolean
  canUndo: boolean
  canRedo: boolean
  /** Counts the changes of the input that were made from outside its text field. */
  inputRevision: number
}

type Listener = () => void

const messageOf = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

const NO_BYTES = new Uint8Array()

/** Holds the work for one source. It outlives the tab, but not the app. */
export class DecoderStore {
  readonly source: DecoderSource
  readonly #listeners = new Set<Listener>()
  /** SECURITY: Keys live only here. No snapshot, undo step or saved chain contains them. */
  readonly #keys = new Map<string, string>()
  readonly #done: Work[] = []
  readonly #undone: Work[] = []
  #state: DecoderState
  #lastId = 0
  #merge: { name: string; time: number } | null = null
  #timer: ReturnType<typeof setTimeout> | undefined
  #running: AbortController | null = null
  #listing: AbortController | null = null

  constructor(source: DecoderSource) {
    this.source = source
    this.#state = {
      input: NO_BYTES,
      steps: [],
      origin: null,
      library: null,
      transforms: [],
      listError: null,
      results: [],
      runError: null,
      isRunning: false,
      canUndo: false,
      canRedo: false,
      inputRevision: 0,
    }
  }

  /** Reads the current state. It is the same object until something changes. */
  readonly get = (): DecoderState => this.#state

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: Listener): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }

  /** Asks the engine for its transforms. Does nothing when they are known or on their way. */
  load(): void {
    if (this.#state.library || this.#listing) return
    const listing = new AbortController()
    this.#listing = listing
    this.#set({ listError: null })
    this.source.list(listing.signal).then(
      (transforms) => {
        if (listing.signal.aborted) return
        this.#listing = null
        this.#set({ transforms, library: libraryOf(transforms) })
        this.#schedule(0)
      },
      (error: unknown) => {
        if (listing.signal.aborted) return
        this.#listing = null
        this.#set({ listError: messageOf(error) })
      }
    )
  }

  /** Stops everything and forgets the keys. */
  dispose(): void {
    clearTimeout(this.#timer)
    this.#running?.abort()
    this.#listing?.abort()
    this.#listing = null
    this.#keys.clear()
  }

  /**
   * Replaces the input.
   *
   * @param way How it changed. The text field already shows what was typed or pasted. Typing in a row
   *   is undone together.
   */
  setInput(
    input: Uint8Array,
    way: "typed" | "pasted" | "replaced" = "replaced"
  ): void {
    if (way === "replaced") {
      this.#set({ inputRevision: this.#state.inputRevision + 1 })
    }
    this.#change({ input }, way === "typed" ? "input" : null)
  }

  /** Adds a step at the end. */
  addStep(transform: string): number {
    const id = this.#nextId()
    this.#change({
      steps: [...this.#state.steps, { id, transform, params: {}, isOn: true }],
    })
    return id
  }

  /** Removes a step and forgets its keys. */
  removeStep(id: number): void {
    this.#forgetKeys(({ id: other }) => other === id)
    this.#change({ steps: this.#state.steps.filter((step) => step.id !== id) })
  }

  /** Moves a step to another place, counted from zero. */
  moveStep(id: number, to: number): void {
    const steps = moveStep(this.#state.steps, id, to)
    if (steps !== this.#state.steps) this.#change({ steps })
  }

  /** Switches a step on or off. */
  setOn(id: number, isOn: boolean): void {
    this.#edit(id, (step) => ({ ...step, isOn }))
  }

  /** Sets a parameter, or takes it back to what the engine uses without one. */
  setParam(id: number, name: string, value: Argument | undefined): void {
    const { steps, library } = this.#state
    const step = steps.find((candidate) => candidate.id === id)
    const param = library
      ?.get(step?.transform ?? "")
      ?.params.find((candidate) => candidate.name === name)
    // SECURITY: A key has its own way, which no list of steps goes through.
    if (param?.kind === "key") throw new Error("A key is not a parameter.")
    this.#edit(
      id,
      (old) => {
        const others = Object.entries(old.params).filter(
          ([other]) => other !== name
        )
        return {
          ...old,
          params: Object.fromEntries(
            value === undefined ? others : [...others, [name, value]]
          ),
        }
      },
      `${id} ${name}`
    )
  }

  /** Sets a key for as long as the app runs. An empty one is forgotten. */
  setKey(id: number, name: string, value: string): void {
    if (value === "") this.#keys.delete(keyPlace(id, name))
    else this.#keys.set(keyPlace(id, name), value)
    this.#invalidate(this.#state.steps.findIndex((step) => step.id === id))
  }

  /** Tells whether a key was entered. The key itself cannot be read back. */
  hasKey(id: number, name: string): boolean {
    return this.#keys.has(keyPlace(id, name))
  }

  /** Removes every step. */
  clearSteps(): void {
    this.#forgetKeys(() => true)
    this.#change({ steps: [], origin: null })
  }

  /** Opens a version of a saved chain in place of the steps. */
  openChain({ id, name, version, steps }: ChainContent): void {
    const library = this.#state.library ?? new Map<string, Transform>()
    this.#forgetKeys(() => true)
    const opened = openedSteps(steps, library, () => this.#nextId())
    this.#change({
      steps: opened,
      origin: { id, name, version, steps: savedSteps(opened, library) },
    })
  }

  /** Remembers which saved version the steps are now. */
  markSaved(origin: Origin): void {
    this.#set({ origin })
  }

  /** The steps as they would be stored. */
  savedSteps(): SavedStep[] {
    return savedSteps(this.#state.steps, this.#state.library ?? new Map())
  }

  /**
   * Makes the output the input, and replaces the steps by the ones that lead back.
   *
   * @throws {Error} When the output cannot be read.
   */
  async swap(signal: AbortSignal): Promise<void> {
    const before = this.#state
    const { steps, library } = before
    if (!library || !this.canSwap()) return
    const reversal = reverseSteps(steps, library)
    if (!("steps" in reversal)) return
    const last = this.lastOutput()
    const input =
      last === null ? before.input : await this.readAll(last, signal)
    signal.throwIfAborted()
    // Someone changed the chain while the output was read.
    if (this.#state.steps !== steps || this.#state.input !== before.input) {
      return
    }
    this.#set({ inputRevision: this.#state.inputRevision + 1 })
    this.#change({ input, steps: reversal.steps, origin: null })
  }

  /** The step that has no way back, or null when input and output can change places. */
  swapBlocker(): Step | null {
    const { steps, library } = this.#state
    if (!library) return null
    const reversal = reverseSteps(steps, library)
    return "blockedBy" in reversal ? reversal.blockedBy : null
  }

  /** Whether input and output can change places now. */
  canSwap(): boolean {
    const { steps, results, runError, isRunning } = this.#state
    const last = this.lastOutput()
    return (
      steps.some(({ isOn }) => isOn) &&
      runError === null &&
      !isRunning &&
      results.every(({ status }) => status === "done" || status === "off") &&
      this.swapBlocker() === null &&
      last !== null &&
      (this.resultOf(last)?.size ?? 0) <= this.source.maxInput
    )
  }

  /** The place of the last step that has a result, or null when none has. */
  lastOutput(): number | null {
    const place = this.#state.results.findLastIndex(
      ({ status }) => status === "done"
    )
    return place < 0 ? null : place
  }

  /** The result of a step by its place. */
  resultOf(place: number): StepResult | null {
    const state = this.#state.results[place]
    return state?.status === "done" ? state.result : null
  }

  /** Reads a range of the output of a step. */
  async readOutput(
    place: number,
    offset: number,
    length: number,
    signal: AbortSignal
  ): Promise<Uint8Array> {
    const result = this.resultOf(place)
    if (!result) throw new Error("This step has no output.")
    const end = Math.min(result.size, offset + length)
    if (!result.isCut || end <= result.bytes.length) {
      return result.bytes.subarray(offset, end)
    }
    const read = await this.source.read(
      this.#request(this.#state.steps.slice(0, place + 1)),
      offset,
      end - offset,
      signal
    )
    // SECURITY: A shorter answer would otherwise be copied as if it were everything.
    if (read.length !== end - offset) {
      throw new Error("The output changed while it was read.")
    }
    return read
  }

  /** Reads the whole output of a step. */
  readAll(place: number, signal: AbortSignal): Promise<Uint8Array> {
    return this.readOutput(place, 0, this.resultOf(place)?.size ?? 0, signal)
  }

  /** Goes back by one change. */
  undo(): void {
    this.#travel(this.#done, this.#undone)
  }

  /** Repeats the change that was undone last. */
  redo(): void {
    this.#travel(this.#undone, this.#done)
  }

  /** Runs the chain again. */
  retry(): void {
    this.#invalidate(0)
  }

  #nextId(): number {
    this.#lastId += 1
    return this.#lastId
  }

  #forgetKeys(matches: (step: Step) => boolean): void {
    const ids = new Set(
      this.#state.steps.filter(matches).map(({ id }) => String(id))
    )
    for (const place of this.#keys.keys()) {
      if (ids.has(place.split(" ", 1)[0] ?? "")) this.#keys.delete(place)
    }
  }

  #edit(id: number, change: (step: Step) => Step, merge: string | null = null) {
    this.#change(
      {
        steps: this.#state.steps.map((step) =>
          step.id === id ? change(step) : step
        ),
      },
      merge
    )
  }

  #work(): Work {
    const { input, steps, origin } = this.#state
    return { input, steps, origin }
  }

  /** Makes a change that can be undone. */
  #change(change: Partial<Work>, merge: string | null = null): void {
    const now = performance.now()
    const continues =
      merge !== null &&
      this.#merge?.name === merge &&
      now - this.#merge.time < MERGE_TIME
    this.#merge = merge === null ? null : { name: merge, time: now }
    if (!continues) this.#done.push(this.#work())
    this.#undone.length = 0
    this.#trimUndo()
    this.#apply({ ...this.#work(), ...change })
  }

  #trimUndo(): void {
    const seen = new Set<Uint8Array>()
    let bytes = 0
    let keep = this.#done.length
    while (keep > 0 && this.#done.length - keep < MOST_UNDO_STEPS) {
      const { input } = this.#done[keep - 1] ?? { input: NO_BYTES }
      if (!seen.has(input)) bytes += input.length
      seen.add(input)
      if (bytes > MOST_UNDO_BYTES) break
      keep -= 1
    }
    this.#done.splice(0, keep)
  }

  #travel(from: Work[], to: Work[]): void {
    const work = from.pop()
    if (!work) return
    this.#merge = null
    to.push(this.#work())
    if (work.input !== this.#state.input) {
      this.#set({ inputRevision: this.#state.inputRevision + 1 })
    }
    this.#apply(work)
  }

  /** Takes over new work, and keeps the results that are still true. */
  #apply(work: Work): void {
    const { input, steps } = this.#state
    const isSame = (place: number) => {
      const [left, right] = [steps[place], work.steps[place]]
      return (
        left !== undefined &&
        left.id === right?.id &&
        left.transform === right.transform &&
        left.isOn === right.isOn &&
        left.params === right.params
      )
    }
    let kept = 0
    if (input === work.input) while (isSame(kept)) kept += 1
    this.#set({
      ...work,
      canUndo: this.#done.length > 0,
      canRedo: this.#undone.length > 0,
    })
    this.#invalidate(kept)
  }

  /** Marks the results from one place on as outdated, and runs the chain again. */
  #invalidate(from: number): void {
    const { steps, results } = this.#state
    this.#running?.abort()
    this.#set({
      results: steps.map(({ isOn }, place) =>
        place < from && results[place]
          ? results[place]
          : { status: isOn ? "running" : "off" }
      ),
      runError: null,
      isRunning: steps.length > 0,
    })
    this.#schedule(RUN_DELAY)
  }

  #schedule(delay: number): void {
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => void this.#run(), delay)
  }

  /** The steps up to a place that are on, with their keys. */
  #request(steps: readonly Step[]): RunRequest {
    return requestOf(
      this.#state.input,
      steps.filter(({ isOn }) => isOn),
      this.#state.library ?? new Map(),
      this.#keys
    )
  }

  async #run(): Promise<void> {
    const { steps, library, input } = this.#state
    this.#running?.abort()
    if (!library) return
    const { source } = this
    const problems = steps.map((step) =>
      step.isOn
        ? problemOf(step, library, source.acceptsKeys, (param) =>
            this.hasKey(step.id, param)
          )
        : null
    )
    const firstProblem = problems.findIndex((problem) => problem !== null)
    const runnable = firstProblem < 0 ? steps : steps.slice(0, firstProblem)
    const request = this.#request(runnable)
    const finish = (
      done: readonly StepResult[],
      failure: { step: number; reason: string } | null,
      runError: RunError | null
    ) => {
      let count = -1
      const results = steps.map((step, place): StepState => {
        const problem = problems[place]
        if (!step.isOn) return { status: "off" }
        if (problem) return { status: "blocked", problem }
        count += 1
        const result = done[count]
        if (result) return { status: "done", result }
        return failure?.step === count
          ? { status: "failed", reason: this.#withoutKeys(failure.reason) }
          : { status: "waiting" }
      })
      this.#set({ results, runError, isRunning: false })
    }

    if (request.steps.length === 0) {
      finish([], null, null)
      return
    }
    if (input.length > source.maxInput) {
      finish([], null, { kind: "tooLarge" })
      return
    }
    if (request.steps.length > source.maxSteps) {
      finish([], null, { kind: "tooManySteps" })
      return
    }
    const running = new AbortController()
    this.#running = running
    try {
      const { steps: done, failure } = await source.run(request, running.signal)
      if (!running.signal.aborted) finish(done, failure, null)
    } catch (error) {
      if (running.signal.aborted) return
      const reason = this.#withoutKeys(messageOf(error))
      finish([], null, { kind: "failed", reason })
    }
  }

  /** SECURITY: A reason is shown and can be copied, so a key must not be in it. */
  #withoutKeys(text: string): string {
    let clean = text
    for (const key of this.#keys.values()) {
      clean = clean.replaceAll(key, HIDDEN_KEY)
    }
    return clean
  }

  #set(change: Partial<DecoderState>): void {
    this.#state = { ...this.#state, ...change }
    for (const listener of this.#listeners) listener()
  }
}
