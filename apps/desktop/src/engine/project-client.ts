/** The engine as the screens of one open project see it. */
import type {
  CallOptions,
  Client,
  CommandName,
  Input,
  Notice,
  ProjectId,
  Result,
} from "@rawbyte/protocol"

import type { ProjectsStore } from "@/projects/store"

/** What a source needs of the engine. */
export type Caller = Pick<Client, "call" | "watch">

/**
 * Passes calls on while its project is the open one.
 *
 * - After that no answer, error or notice arrives any more, so nothing of the old project can reach
 *   the screen of the next one. A call that was under way stays without an answer on purpose.
 * - After a crash of the engine, `ready` arrives only when the project is open again. Reading
 *   earlier would fail.
 */
export class ProjectClient implements Caller {
  readonly #client: Caller
  readonly #store: Pick<ProjectsStore, "get" | "onReturn" | "whenClosed">
  readonly #project: ProjectId

  constructor(
    client: Caller,
    store: Pick<ProjectsStore, "get" | "onReturn" | "whenClosed">,
    project: ProjectId
  ) {
    this.#client = client
    this.#store = store
    this.#project = project
  }

  /** Runs a command, as the client itself does. */
  async call<Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    options?: CallOptions
  ): Promise<Result<Name>> {
    if (!this.#isOpen()) return silence()
    try {
      const result = await this.#client.call(command, input, options)
      return this.#isOpen() ? result : await silence()
    } catch (error) {
      // Closing stops what still runs. That is no failure that the old screen should show.
      await this.#store.whenClosed()
      if (this.#isOpen()) throw error
      return silence()
    }
  }

  /** Hears notices, as the client itself does. */
  async watch(hear: (notice: Notice) => void): Promise<() => void> {
    const ready: Notice = { state: { state: "ready" } }
    const pass = (notice: Notice) => {
      if (this.#isOpen()) hear(notice)
    }
    const stop = await this.#client.watch((notice) => {
      const isReady = "state" in notice && notice.state.state === "ready"
      if (!isReady) pass(notice)
    })
    const forget = this.#store.onReturn(() => pass(ready))
    pass(ready)
    return () => {
      forget()
      stop()
    }
  }

  #isOpen(): boolean {
    return this.#store.get().open?.id === this.#project
  }
}

/** Never settles. Each call has its own, so that it can be freed together with its caller. */
const silence = () => new Promise<never>(() => undefined)
