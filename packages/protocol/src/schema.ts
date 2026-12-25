import type { PermissionClass, Risk } from "./generated/types.ts"
import { definitions } from "./generated/schemas.ts"

/** The part of JSON Schema that the generated files use. `true` accepts everything. */
export type Schema =
  | true
  | {
      readonly $ref?: string
      readonly type?: string | readonly string[]
      readonly const?: unknown
      readonly enum?: readonly unknown[]
      readonly oneOf?: readonly Schema[]
      readonly anyOf?: readonly Schema[]
      readonly items?: Schema
      readonly properties?: Readonly<Record<string, Schema>>
      readonly required?: readonly string[]
      readonly additionalProperties?: Schema | false
      readonly minimum?: number
      readonly maximum?: number
      readonly pattern?: string
    }

/** How a command can be reversed. */
export type Undo =
  | { readonly kind: "not_needed" | "supported" | "reverses" }
  | { readonly kind: "impossible"; readonly reason: string }

/** The fixed facts about a command. */
export interface CommandFacts {
  /** One plain sentence. */
  readonly summary: string
  /** What the command can affect. */
  readonly class: PermissionClass
  /** Lowest risk of any use. A forecast gives the risk of one action. */
  readonly risk: Risk
  readonly undo: Undo
  /** Whether scripts, packs and agents can never run it. */
  readonly personOnly: boolean
  /** Whether a call must name the open project, must not name one, or may. */
  readonly place: "installation" | "project" | "either"
  /** Name of the schema of its output. */
  readonly output: string
}

/**
 * Finds the first place where a value does not match.
 *
 * Objects are closed: a field that the schema does not name is a problem, because the interface
 * and the engine always have the same version.
 *
 * @returns The path of that place, or `undefined` when everything matches. The path never contains
 * a value, so it is safe to log.
 */
export function findProblem(
  schema: Schema,
  value: unknown,
  path = "$"
): string | undefined {
  if (schema === true) return undefined
  if (schema.$ref !== undefined) {
    const target = definitions[schema.$ref]
    return target === undefined ? path : findProblem(target, value, path)
  }
  const members = schema.oneOf ?? schema.anyOf
  if (members !== undefined) {
    const matches = members.some(
      (member) => findProblem(member, value, path) === undefined
    )
    return matches ? undefined : path
  }
  if ("const" in schema && value !== schema.const) return path
  if (schema.enum !== undefined && !schema.enum.includes(value)) return path
  if (schema.type !== undefined) {
    const types = typeof schema.type === "string" ? [schema.type] : schema.type
    if (!types.some((type) => hasType(type, value))) return path
  }
  if (typeof value === "string") {
    const isWrong =
      schema.pattern !== undefined &&
      !new RegExp(schema.pattern, "u").test(value)
    return isWrong ? path : undefined
  }
  if (typeof value === "number") {
    const isWrong =
      value < (schema.minimum ?? -Infinity) ||
      value > (schema.maximum ?? Infinity)
    return isWrong ? path : undefined
  }
  if (Array.isArray(value))
    return findInItems(schema.items ?? true, value, path)
  if (isObject(value)) return findInFields(schema, value, path)
  return undefined
}

function findInItems(
  schema: Schema,
  items: readonly unknown[],
  path: string
): string | undefined {
  for (const [index, item] of items.entries()) {
    const problem = findProblem(schema, item, `${path}[${index}]`)
    if (problem !== undefined) return problem
  }
  return undefined
}

function findInFields(
  schema: Exclude<Schema, true>,
  value: Readonly<Record<string, unknown>>,
  path: string
): string | undefined {
  const missing = schema.required?.find((name) => !Object.hasOwn(value, name))
  if (missing !== undefined) return `${path}.${missing}`
  const known = schema.properties ?? {}
  for (const [name, field] of Object.entries(value)) {
    if (Object.hasOwn(known, name)) {
      const problem = findProblem(known[name] ?? true, field, `${path}.${name}`)
      if (problem !== undefined) return problem
      continue
    }
    // The names of these fields come from the message, so they stay out of the path.
    const rest = schema.additionalProperties ?? false
    if (rest === false) return `${path}.*`
    const problem = findProblem(rest, field, `${path}.*`)
    if (problem !== undefined) return problem
  }
  return undefined
}

function hasType(type: string, value: unknown): boolean {
  switch (type) {
    case "null":
      return value === null
    case "array":
      return Array.isArray(value)
    case "object":
      return isObject(value)
    case "integer":
      return Number.isInteger(value)
    default:
      return typeof value === type
  }
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}
