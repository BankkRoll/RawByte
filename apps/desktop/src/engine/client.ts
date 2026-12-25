/** The one connection between the interface and the engine. */
import { invoke, isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { type Bridge, Client } from "@rawbyte/protocol"

/** The event that carries the notices. The shell uses the same name. */
const NOTICE = "engine"

const shell: Bridge = {
  call: (request) => invoke("engine_call", { request }),
  forecast: (request) => invoke("engine_forecast", { request }),
  state: () => invoke("engine_state"),
  listen: (hear) => listen(NOTICE, ({ payload }) => hear(payload)),
}

/** Calls the engine through the app, or null in a plain browser, where there is no engine. */
export const engine: Client | null = isTauri() ? new Client(shell) : null
