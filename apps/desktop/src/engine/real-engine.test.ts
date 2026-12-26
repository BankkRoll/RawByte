/**
 * The same source against a real engine process.
 *
 * It needs two programs and is skipped without them:
 *
 * ```text
 * cargo build -p rawbyte-engine --bins --example bridge
 * RAWBYTE_ENGINE=<path of rawbyte-engine> RAWBYTE_BRIDGE=<path of bridge> pnpm test
 * ```
 */
import { spawn } from "node:child_process"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { createInterface } from "node:readline"
import {
  Client,
  type ApprovalId,
  type Bridge,
  type ProjectId,
} from "@rawbyte/protocol"
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest"

import type { SearchPage, TrafficSource } from "@/traffic/source"
import { createApprovalSource } from "./approval-source"
import { createPermissionsSource } from "./permissions-source"
import { createTrafficSource } from "./traffic-source"

const { RAWBYTE_ENGINE: engine, RAWBYTE_BRIDGE: helper } = process.env
const COUNT = 450

interface Line {
  id?: number
  ok?: unknown
  error?: unknown
  notice?: unknown
  project?: ProjectId
}

/** Starts the helper, which speaks to the engine as the app's backend does. */
async function start(folder: string) {
  const child = spawn(helper ?? "", [engine ?? "", folder, String(COUNT)], {
    stdio: ["pipe", "pipe", "inherit"],
  })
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
  const project = await new Promise<ProjectId>((resolve, reject) => {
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
  return { bridge, project, stop }
}

describe.skipIf(engine === undefined || helper === undefined)(
  "a real engine",
  () => {
    const { signal } = new AbortController()
    let folder: string
    let running: Awaited<ReturnType<typeof start>>
    let client: Client
    let source: TrafficSource

    const search = (more: Partial<Parameters<typeof source.search>[0]>) =>
      source.search(
        { query: "", sort: null, cursor: null, skip: 0, limit: 200, ...more },
        signal
      )
    const paths = (page: SearchPage) =>
      page.rows.map((row) => row.traffic.untrusted_content.path)

    beforeAll(async () => {
      folder = await mkdtemp(join(tmpdir(), "rawbyte-"))
      running = await start(folder)
      client = new Client(running.bridge)
      await new Promise<void>((resolve) => {
        void client.watch((notice) => {
          if ("state" in notice && notice.state.state === "ready") resolve()
        })
      })
      await client.call("project.open", { id: running.project })
      source = createTrafficSource(client, running.project)
    }, 60_000)

    afterAll(async () => {
      await running.stop()
      await rm(folder, { recursive: true, force: true })
    }, 60_000)

    it("pages, sorts, skips and counts", async () => {
      const first = await search({})
      expect(first).toMatchObject({ total: COUNT, newest_first: true })
      expect(paths(first)[0]).toBe(`/${COUNT - 1}`)
      const second = await search({ cursor: first.next_cursor })
      const third = await search({ skip: 400 })
      expect(paths(second)[0]).toBe(`/${COUNT - 201}`)
      expect(paths(third)).toEqual(
        Array.from({ length: 50 }, (_, number) => `/${49 - number}`)
      )
      const fastest = await search({
        sort: { field: "duration", descending: false },
        limit: 2,
      })
      expect(paths(fastest)).toEqual(["/0", "/1"])
      expect(fastest.rows[0]?.context).toMatchObject({
        number: 1,
        source: "browser",
      })
    })

    it("reads headers, details and parts", async () => {
      const { rows } = await search({ limit: 3 })
      const ids = rows.map((row) => row.id)
      const columns = [
        { side: "request" as const, name: "x-n" },
        { side: "response" as const, name: "x-n" },
      ]
      expect(await source.headers(ids, columns, signal)).toEqual([
        ["449", null],
        ["448", null],
        ["447", null],
      ])
      const id = ids[0]
      if (id === undefined) throw new Error("no rows")
      expect(await source.details(id, signal)).toMatchObject({
        is_encrypted: true,
        timings: null,
        redirects: [],
      })
      const part = await source.read(
        id,
        { side: "response", offset: 1, length: 3, decoded: false },
        signal
      )
      expect(part.content.untrusted_content.text).toBe("ell")
    })

    it("tells about a change and takes it back", async () => {
      const [row] = (await search({ limit: 1 })).rows
      if (row === undefined) throw new Error("no rows")
      const hear = vi.fn()
      const stop = source.watch(hear)
      await vi.waitFor(() => expect(hear).toHaveBeenCalledTimes(1))
      const { action } = await source.annotate({
        exchanges: [row.id],
        color: "red",
      })
      await vi.waitFor(() => expect(hear).toHaveBeenCalledTimes(2))
      expect((await source.get(row.id, signal)).row.color).toBe("red")
      await source.undo(action)
      expect((await source.get(row.id, signal)).row.color).toBeNull()
      stop()
    })

    it("really stops a search that takes long", async () => {
      const oldest = { field: "time", descending: false } as const
      const [row] = (await search({ sort: oldest, limit: 1 })).rows
      if (row === undefined) throw new Error("no rows")
      const slow = {
        id: row.id,
        side: "request",
        decoded: false,
        pattern: "a.*?b|a",
        is_regex: true,
        match_case: true,
        limit: 10_000,
      } as const
      const controller = new AbortController()
      // As many as there are readers: if one went on, the next read would have to wait for it.
      const searches = Array.from({ length: 4 }, () =>
        source
          .find(slow, controller.signal)
          .catch((error: unknown) => error as Error)
      )
      await new Promise((resolve) => setTimeout(resolve, 500))
      const start = performance.now()
      controller.abort(new Error("stopped"))
      expect(await Promise.all(searches)).toEqual(
        Array.from({ length: 4 }, () => new Error("stopped"))
      )
      await search({ limit: 1 })
      expect(performance.now() - start).toBeLessThan(3000)
    })

    it("changes the scope only after a yes to the question that was read", async () => {
      const { project } = running
      const approvals = createApprovalSource(client, project)
      const change = (host: string) => {
        let onAsked: (id: ApprovalId) => void = () => undefined
        const asked = new Promise<ApprovalId>((resolve) => (onAsked = resolve))
        const input = { include: [host] }
        const done = client.call("scope.set", input, { project, onAsked })
        return { asked, done }
      }
      const included = async () =>
        (await client.call("scope.show", {}, { project })).data.scope.include

      const refused = change("no.example")
      refused.done.catch(() => undefined)
      const no = { choice: "deny", message: "Not this one." } as const
      await approvals.answer(await refused.asked, no)
      await expect(refused.done).rejects.toThrow("Not this one.")
      expect(await included()).toEqual([])

      const allowed = change("yes.example")
      const id = await allowed.asked
      const question = await approvals.question(id, "once")
      expect(question.changes[0]?.after).toEqual([
        { kind: "text", text: "yes.example" },
      ])
      const wrong = { choice: "once", fingerprint: "0".repeat(64) } as const
      await expect(approvals.answer(id, wrong)).rejects.toMatchObject({
        kind: "changed",
      })
      expect(await included()).toEqual([])
      const { fingerprint } = question
      await approvals.answer(id, { choice: "once", fingerprint })
      await allowed.done
      expect(await included()).toEqual(["yes.example"])
      await expect(approvals.question(id, "once")).rejects.toMatchObject({
        kind: "ended",
      })

      const permissions = createPermissionsSource(client, project)
      expect(await permissions.rules()).toEqual([])
      const answers = await permissions.answers()
      expect(answers.map(({ answer }) => answer)).toEqual([
        "allowed_once",
        "declined",
      ])
    })

    it("refuses a call for another project", async () => {
      const other = createTrafficSource(client, `prj_${"1".repeat(32)}`)
      await expect(other.check("status:200", signal)).rejects.toThrow()
    })
  }
)
