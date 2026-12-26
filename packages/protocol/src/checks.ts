/**
 * Checks what the engine sends against the schemas that come from its own definitions.
 *
 * The client loads this file with its first call: the schemas are large, and the window has to
 * appear before.
 */
import { received } from "./generated/schemas.ts"
import { findProblem } from "./schema.ts"

/**
 * Compares a value with a schema.
 *
 * @param name Name of what the engine sends, such as `Reply`.
 * @returns The place of the first problem, or undefined when the value has the right shape. A name
 *   without a schema is a problem too.
 */
export function problemOf(name: string, value: unknown): string | undefined {
  const schema = received[name]
  return schema === undefined ? "$" : findProblem(schema, value)
}
