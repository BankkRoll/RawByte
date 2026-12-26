/** Checks everything that comes from the engine. The client loads it with its first call. */
import { EngineError } from "./client.ts"
import { facts } from "./generated/facts.ts"
import { received } from "./generated/schemas.ts"
import type { CommandError } from "./generated/types.ts"
import { findProblem } from "./schema.ts"

/** What this module offers. */
export type Checks = Pick<
  typeof import("./checks.ts"),
  "matches" | "outputOf" | "read" | "fail"
>

/** Tells whether a value has the shape with this name. */
export function matches(name: string, value: unknown): boolean {
  const schema = received[name]
  return schema !== undefined && findProblem(schema, value) === undefined
}

/** Names the shape of what a command returns. */
export function outputOf(command: keyof typeof facts): string {
  return facts[command].output
}

/** Checks a value that the engine sent before it gets its type. */
export function read(name: string, value: unknown): unknown {
  const schema = received[name]
  const problem = schema === undefined ? "$" : findProblem(schema, value)
  if (problem !== undefined) throw unreadable(`${name} at ${problem}`)
  return value
}

/** Turns what a bridge rejected with into an {@link EngineError}. */
export function fail(reason: unknown): never {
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
