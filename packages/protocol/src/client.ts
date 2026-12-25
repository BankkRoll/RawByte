import { facts } from "./generated/facts.ts"
import { received } from "./generated/schemas.ts"
import type {
  CommandError,
  Commands,
  Forecast,
  Notice,
  Reply,
} from "./generated/types.ts"
import { findProblem } from "./schema.ts"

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

/** One call as the app's backend receives it. It cannot say who is calling. */
export interface Request {
  readonly command: CommandName
  readonly input: unknown
  readonly project: ProjectId | null
  readonly operation: string | null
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
}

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
   * @example
   * const { data } = await client.call("traffic.search", { query: "status:500" }, { project })
   */
  async call<Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    options: CallOptions = {}
  ): Promise<Result<Name>> {
    const request = toRequest(command, input, options)
    const answer = await this.#bridge.call(request).catch(fail)
    const reply = read("Reply", answer) as Result<Name>
    read(facts[command].output, reply.data)
    return reply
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

function matches(name: string, value: unknown): boolean {
  const schema = received[name]
  return schema !== undefined && findProblem(schema, value) === undefined
}

/** Checks a value that the engine sent before it gets its type. */
function read(name: string, value: unknown): unknown {
  const schema = received[name]
  const problem = schema === undefined ? "$" : findProblem(schema, value)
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
