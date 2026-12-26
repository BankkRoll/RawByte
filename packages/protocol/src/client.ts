import { outputs } from "./generated/facts.ts"
import type {
  CommandError,
  Commands,
  Forecast,
  Notice,
  Reply,
} from "./generated/types.ts"

/** Compares a value with the schema of this name. Null until the first call has loaded it. */
let problemOf: typeof import("./checks.ts").problemOf | null = null

async function loadChecks(): Promise<void> {
  problemOf = (await import("./checks.ts")).problemOf
}

/** Name of a command. */
export type CommandName = keyof Commands

/** What a command takes. */
export type Input<Name extends CommandName> = Commands[Name]["input"]

/** What a command returned. */
export type Result<Name extends CommandName> = Omit<Reply, "data"> & {
  data: Commands[Name]["output"]
}

/** Identifier of a project. */
export type ProjectId = Commands["project.open"]["input"]["id"]

/** Identifier of a question to the person. */
export type ApprovalId = Commands["approval.answer"]["input"]["id"]

/** One call as the app's backend receives it. It cannot say who is calling. */
export interface Request {
  readonly command: CommandName
  readonly input: unknown
  readonly project: ProjectId | null
  readonly operation: string | null
  /** Number for {@link Bridge.cancel} and for the notice that the call asks the person. */
  readonly ticket?: number
}

/**
 * The way to the app's backend, which alone can reach the engine.
 *
 * Everything that comes out of it is `unknown` on purpose: the client checks it.
 */
export interface Bridge {
  /** Runs a command. Rejects with the engine's error. */
  call: (request: Request) => Promise<unknown>
  /** Describes what a command would do. Rejects with the engine's error. */
  forecast: (request: Request) => Promise<unknown>
  /** Stops the call with this ticket, or does nothing when it has ended. */
  cancel: (ticket: number) => void
  /** Reads the current state, in the form of a notice. */
  state: () => Promise<unknown>
  /** Hears every later notice until the returned function is called. */
  listen: (hear: (notice: unknown) => void) => Promise<() => void>
}

/** Choices for one call. */
export interface CallOptions {
  /** The project that the person is looking at. The engine refuses the call when another is open. */
  readonly project?: ProjectId
  /** Name of this attempt. Repeating a call with it returns the first result. */
  readonly operation?: string
  /**
   * Stops waiting at once and asks the engine to stop. The promise then rejects with the signal's
   * reason. A change may already be done, and a call with `operation` goes on.
   */
  readonly signal?: AbortSignal | undefined
  /**
   * Hears which question the person has to answer before the call goes on. Read it with
   * `approval.question` and answer it with `approval.answer`, for the same `project`. It is called
   * again when the action changed in between, and the earlier question is then over.
   */
  readonly onAsked?: ((id: ApprovalId) => void) | undefined
}

/** Shared by every client of the page, so that no two running calls have the same ticket. */
let lastTicket = 0

/** A call that failed. */
export class EngineError extends Error {
  override readonly name = "EngineError"
  /** What the engine said. */
  readonly details: CommandError

  constructor(details: CommandError, options?: ErrorOptions) {
    super(details.reason, options)
    this.details = details
  }
}

/** Calls commands and checks every answer before the interface sees it. */
export class Client {
  readonly #bridge: Bridge

  constructor(bridge: Bridge) {
    this.#bridge = bridge
  }

  /**
   * Runs a command.
   *
   * @throws {EngineError} When the command failed or its answer cannot be trusted.
   * @throws The reason of `options.signal` when it stopped the call.
   * @example
   * const { data } = await client.call("traffic.search", { query: "status:500" }, { project })
   */
  async call<Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    options: CallOptions = {}
  ): Promise<Result<Name>> {
    if (problemOf === null) await loadChecks()
    const request = toRequest(command, input, options)
    const answer = await this.#send(request, options)
    const reply = read("Reply", answer) as Result<Name>
    read(outputs[command], reply.data)
    return reply
  }

  async #send(request: Request, options: CallOptions): Promise<unknown> {
    const { signal, onAsked } = options
    if (signal === undefined && onAsked === undefined) {
      return this.#bridge.call(request).catch(fail)
    }
    signal?.throwIfAborted()
    lastTicket += 1
    const ticket = lastTicket
    if (onAsked === undefined) return this.#start(request, ticket, signal)
    // Listening starts first, because the question can come at once.
    const stop = await this.#bridge
      .listen((value) => {
        if (!matches("Notice", value)) return
        const notice = value as Notice
        if ("asking" in notice && notice.asking.ticket === ticket) {
          onAsked(notice.asking.approval)
        }
      })
      .catch(fail)
    try {
      signal?.throwIfAborted()
      return await this.#start(request, ticket, signal)
    } finally {
      stop()
    }
  }

  #start(
    request: Request,
    ticket: number,
    signal?: AbortSignal
  ): Promise<unknown> {
    const answer = this.#bridge.call({ ...request, ticket }).catch(fail)
    if (signal === undefined) return answer
    return new Promise((resolve, reject) => {
      const stop = () => {
        this.#bridge.cancel(ticket)
        // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
        reject(signal.reason)
      }
      signal.addEventListener("abort", stop, { once: true })
      answer
        .then(resolve, reject)
        .finally(() => signal.removeEventListener("abort", stop))
    })
  }

  /**
   * Describes what a command would do and whether it would run, without running it.
   *
   * @throws {EngineError} When the input is wrong or the answer cannot be trusted.
   */
  async forecast<Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    options: CallOptions = {}
  ): Promise<Forecast> {
    if (problemOf === null) await loadChecks()
    const request = toRequest(command, input, options)
    const answer = await this.#bridge.forecast(request).catch(fail)
    return read("Forecast", answer) as Forecast
  }

  /**
   * Hears the current state and then every change and event.
   *
   * Read everything again after each `ready` and `missed`: the engine may be a new one, or events
   * were dropped.
   *
   * @returns A function that ends it.
   */
  async watch(hear: (notice: Notice) => void): Promise<() => void> {
    if (problemOf === null) await loadChecks()
    const news = { arrived: false }
    const pass = (value: unknown) => {
      const isKnown = matches("Notice", value)
      hear(
        isKnown ? (value as Notice) : { event: { kind: "missed", count: 1 } }
      )
    }
    // Listening starts first, so that a change between the two steps is not lost.
    const stop = await this.#bridge.listen((notice) => {
      news.arrived = true
      pass(notice)
    })
    const state = await this.#bridge.state()
    if (!news.arrived) pass(state)
    return stop
  }
}

function toRequest(
  command: CommandName,
  input: unknown,
  options: CallOptions
): Request {
  const { project = null, operation = null } = options
  return { command, input, project, operation }
}

/** SECURITY: without the checks nothing matches, so nothing unchecked ever passes. */
const findProblem = (name: string, value: unknown) =>
  problemOf === null ? "$" : problemOf(name, value)

const matches = (name: string, value: unknown) =>
  findProblem(name, value) === undefined

/** Checks a value that the engine sent before it gets its type. */
function read(name: string, value: unknown): unknown {
  const problem = findProblem(name, value)
  if (problem !== undefined) throw unreadable(`${name} at ${problem}`)
  return value
}

function fail(reason: unknown): never {
  if (matches("CommandError", reason)) {
    throw new EngineError(reason as CommandError)
  }
  throw unreadable("CommandError")
}

/** The command may have run, so repeating it is not called safe. */
function unreadable(where: string): EngineError {
  return new EngineError(
    {
      code: "internal",
      reason: "The engine gave an answer that cannot be read.",
      sent: "unknown",
      retry: "unsafe",
      next: "Check the result before you try again.",
    },
    { cause: where }
  )
}
