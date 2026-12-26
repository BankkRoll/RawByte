/**
 * A real engine process for tests.
 *
 * It needs two programs, and the tests are skipped without them:
 *
 * ```text
 * cargo build -p rawbyte-engine --bins --example bridge
 * RAWBYTE_ENGINE=<path of rawbyte-engine> RAWBYTE_BRIDGE=<path of bridge> pnpm test
 * ```
 */
import { execFileSync, spawn } from "node:child_process"
import { join } from "node:path"
import { createInterface } from "node:readline"
import type { Bridge, Client, ProjectId } from "@rawbyte/protocol"

const { RAWBYTE_ENGINE: engine, RAWBYTE_BRIDGE: helper } = process.env

/** Whether the two programs are there. */
export const hasEngine = engine !== undefined && helper !== undefined

interface Line {
  id?: number
  ok?: unknown
  error?: unknown
  notice?: unknown
  /** Null when none was asked for. */
  project?: ProjectId | null
}

/** An engine that runs for a test. */
export interface RunningEngine {
  bridge: Bridge
  /** The project that was made before the start, or null. */
  project: ProjectId | null
  /** Ends the engine's process at once, as a crash does. The helper starts it again. */
  crash: () => void
  /** Quits the engine as the app does. */
  stop: () => Promise<unknown>
}

/**
 * Starts the helper, which speaks to the engine as the app's backend does.
 *
 * @param options.folder Where everything is kept.
 * @param options.count Exchanges of the project that is made before the start. None is made with 0.
 * @param options.projects The projects folder, when it is not inside the first one.
 */
export async function startEngine({
  folder,
  count,
  projects = join(folder, "projects"),
}: {
  folder: string
  count: number
  projects?: string
}): Promise<RunningEngine> {
  const child = spawn(
    helper ?? "",
    [engine ?? "", folder, String(count), projects],
    { stdio: ["pipe", "pipe", "inherit"] }
  )
  const waiting = new Map<
    number,
    { resolve: (value: unknown) => void; reject: (reason: unknown) => void }
  >()
  const listeners = new Set<(notice: unknown) => void>()
  let last = 0
  const ask = (action: string, value: unknown) =>
    new Promise<unknown>((resolve, reject) => {
      last += 1
      waiting.set(last, { resolve, reject })
      child.stdin.write(
        `${JSON.stringify({ id: last, do: action, with: value })}\n`
      )
    })
  const project = await new Promise<ProjectId | null>((resolve, reject) => {
    child.once("error", reject)
    createInterface({ input: child.stdout }).on("line", (text) => {
      const line = JSON.parse(text) as Line
      if (line.project !== undefined) resolve(line.project)
      if (line.notice !== undefined) {
        listeners.forEach((hear) => hear(line.notice))
      }
      if (line.id === undefined) return
      const caller = waiting.get(line.id)
      waiting.delete(line.id)
      if (line.error === undefined) caller?.resolve(line.ok)
      else caller?.reject(line.error)
    })
  })
  const bridge: Bridge = {
    call: (request) => ask("call", request),
    forecast: (request) => ask("forecast", request),
    cancel: (ticket) => void ask("cancel", ticket),
    state: () => ask("state", null),
    listen: (hear) => {
      listeners.add(hear)
      return Promise.resolve(() => listeners.delete(hear))
    },
  }
  const stop = () =>
    new Promise((resolve) => {
      child.once("exit", resolve)
      child.stdin.end()
    })
  return { bridge, project, crash: () => endChildOf(child.pid), stop }
}

/** Ends the one process that the helper has started. */
function endChildOf(parent: number | undefined): void {
  if (parent === undefined) throw new Error("the helper does not run")
  if (process.platform === "win32") {
    execFileSync("powershell", [
      "-NoProfile",
      "-Command",
      `Get-CimInstance Win32_Process -Filter "ParentProcessId=${parent} AND Name='rawbyte-engine.exe'" | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }`,
    ])
  } else execFileSync("pkill", ["-KILL", "-P", String(parent)])
}

/** Waits until the engine can be used. */
export async function untilReady(client: Client): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    client
      .watch((notice) => {
        if ("state" in notice && notice.state.state === "ready") resolve()
      })
      .catch(reject)
  })
}
