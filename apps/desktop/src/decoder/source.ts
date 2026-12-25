/**
 * Where the Decoder gets its transforms from.
 *
 * The screen knows no transform by itself. The engine lists them with their parameters, runs them
 * and looks for formats. Tests and the lab use a source in memory.
 */
import type {
  Argument,
  Failure,
  ParamOutput,
  StepInput,
  SuggestionOutput,
  TransformOutput,
} from "@rawbyte/protocol"

export type { Argument, Failure, StepInput }

/** One parameter of a transform. */
export type Param = ParamOutput & {
  /** What the engine uses when none is given. Missing when it does not say. */
  default?: Argument | null
}

/** One transform. */
export type Transform = Omit<TransformOutput, "params"> & {
  params: readonly Param[]
}

/** A transform that may fit some bytes. */
export type Suggestion = SuggestionOutput

/**
 * The value of a key parameter.
 *
 * SECURITY: It travels apart from the other parameters, so that nothing that stores, compares or
 * shows a step can pick it up.
 */
export type KeyValue = {
  /** Step, counted from zero. */
  step: number
  name: string
  value: string
}

/** Steps to run on some bytes. */
export type RunRequest = {
  input: Uint8Array
  steps: readonly StepInput[]
  keys: readonly KeyValue[]
}

/** What one step returned. */
export type StepResult = {
  /** Full name of the transform. */
  transform: string
  size: number
  /** The output, or its start. */
  bytes: Uint8Array
  isCut: boolean
}

/** What a run returned. */
export type RunResult = {
  /** One for each step that finished. */
  steps: readonly StepResult[]
  /** The step that failed. Later ones did not run. */
  failure: Failure | null
}

/** One step of a saved chain. A key is never part of it. */
export type SavedStep = {
  transform: string
  params: Readonly<Record<string, Argument>>
  /** Whether the step runs. */
  on: boolean
}

/** One saved chain in a list. */
export type SavedChain = {
  id: string
  name: string
  /** The latest version. */
  version: number
  /** Milliseconds since the Unix epoch. */
  savedAt: number
  /** Number of steps. */
  steps: number
}

/** One version of a saved chain. It never changes. */
export type ChainVersion = Pick<SavedChain, "version" | "savedAt" | "steps">

/** A version with its steps. */
export type ChainContent = {
  id: string
  name: string
  version: number
  steps: readonly SavedStep[]
}

/** What to store. */
export type ChainDraft = {
  /** The chain that gets another version, or null for a new chain. */
  id: string | null
  name: string
  /** The version that the change is based on. Storing fails when a later one exists. */
  after: number | null
  steps: readonly SavedStep[]
}

/** Stores chains. A version is written once, so an earlier use keeps what it was built with. */
export type ChainStore = {
  list: (signal: AbortSignal) => Promise<readonly SavedChain[]>
  versions: (
    id: string,
    signal: AbortSignal
  ) => Promise<readonly ChainVersion[]>
  get: (
    id: string,
    version: number,
    signal: AbortSignal
  ) => Promise<ChainContent>
  save: (draft: ChainDraft) => Promise<{ id: string; version: number }>
}

/** Everything that the Decoder asks for. Each call rejects with an error that can be shown. */
export type DecoderSource = {
  /** Largest input in bytes. */
  maxInput: number
  /** Most steps in one run. */
  maxSteps: number
  /** Whether keys can be handed over for one run. */
  acceptsKeys: boolean
  /** Null while nothing can store chains. */
  chains: ChainStore | null
  list: (signal: AbortSignal) => Promise<readonly Transform[]>
  run: (request: RunRequest, signal: AbortSignal) => Promise<RunResult>
  /**
   * Reads a range of the output of the last step, for outputs that a run returns only in part.
   *
   * Returns fewer bytes only at the end of the output.
   */
  read: (
    request: RunRequest,
    offset: number,
    length: number,
    signal: AbortSignal
  ) => Promise<Uint8Array>
  suggest: (
    input: Uint8Array,
    signal: AbortSignal
  ) => Promise<readonly Suggestion[]>
}
