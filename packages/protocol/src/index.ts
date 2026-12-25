/**
 * Typed access to the engine for the interface.
 *
 * The types, schemas and facts in `generated/` come from the engine's Rust definitions.
 */
export * from "./client.ts"
export { facts } from "./generated/facts.ts"
export type * from "./generated/types.ts"
export type { CommandFacts, Undo } from "./schema.ts"
