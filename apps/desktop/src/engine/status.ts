/** Whether the interface can reach the engine process that owns traffic, storage and jobs. */
export type EngineStatus = "connected" | "disconnected"

/**
 * The state of the engine connection.
 *
 * NOTE: This build ships without the engine, so the only honest answer is that it is not
 * connected. Every feature that needs the engine reads this value and explains itself.
 */
export const ENGINE_STATUS: EngineStatus = "disconnected"
