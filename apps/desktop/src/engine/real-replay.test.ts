/** Replay against a real engine process and a local server. See `testing/real-engine.ts`. */
import { mkdtemp, rm } from "node:fs/promises"
import {
  type AddressInfo,
  createServer,
  type Server,
  type Socket,
} from "node:net"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { type ApprovalId, Client, type ProjectId } from "@rawbyte/protocol"
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest"

import { engineReplay } from "@/replay/engine-source"
import type { Draft, ReplaySource, TabId } from "@/replay/source"
import { ReplayStore } from "@/replay/store"
import { bytesOf, textOf } from "@/traffic/format/bytes"
import { readBytes } from "@/traffic/message-document"

import { createApprovalSource } from "./approval-source"
import { hasEngine, startEngine, untilReady } from "./testing/real-engine"
import { createTrafficSource } from "./traffic-source"

const TIMEOUT = 20_000
const HELLO = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"
/** Control characters, a second head and bytes that are no text. */
const HOSTILE = Buffer.concat([
  Buffer.from("HTTP/1.1 200 \x1b[31mOK\r\nX-A: \x1b]0;a\x07<img src=x>\r\n"),
  Buffer.from("Content-Length: 4\r\n\r\n"),
  Buffer.from([0, 255, 13, 10]),
])

/** Answers by path and remembers every byte that arrived, one entry for each connection. */
async function startServer() {
  const received: Buffer[] = []
  const sockets = new Set<Socket>()
  const server: Server = createServer((socket) => {
    const place = received.push(Buffer.alloc(0)) - 1
    let answered = 0
    sockets.add(socket)
    socket.on("close", () => sockets.delete(socket))
    // A client that is cancelled resets the connection.
    socket.on("error", () => undefined)
    socket.on("data", (bytes) => {
      const all = Buffer.concat([
        received[place] ?? bytes.subarray(0, 0),
        bytes,
      ])
      received[place] = all
      const heads = all.toString("latin1").split("\r\n\r\n").slice(0, -1)
      for (const head of heads.slice(answered)) {
        answered += 1
        if (head.includes(" /hang ")) continue
        if (head.includes(" /half ")) socket.write(HELLO.slice(0, -2))
        else if (head.includes(" /drop ")) socket.destroy()
        else if (head.includes(" /hostile ")) socket.write(HOSTILE)
        else if (head.includes(" /away ")) {
          socket.write(
            "HTTP/1.1 302 Found\r\nLocation: http://other.example/\r\nContent-Length: 0\r\n\r\n"
          )
        } else socket.write(HELLO)
      }
    })
  })
  await new Promise<void>((resolve) => {
    server.listen(0, "127.0.0.1", resolve)
  })
  const { port } = server.address() as AddressInfo
  const stop = async () => {
    for (const socket of sockets) socket.destroy()
    await new Promise((resolve) => server.close(resolve))
  }
  return { port, received, stop }
}

describe.skipIf(!hasEngine)("Replay with a real engine", () => {
  const { signal } = new AbortController()
  let folder: string
  let running: Awaited<ReturnType<typeof startEngine>>
  let server: Awaited<ReturnType<typeof startServer>>
  let project: ProjectId
  let client: Client
  let source: ReplaySource
  let store: ReplayStore

  const ready = () =>
    vi.waitFor(() => expect(store.get().status).toBe("ready"), TIMEOUT)

  /** Makes a request that is stored and checked. */
  const open = async (
    message: string | Uint8Array,
    more: Partial<Draft> = {}
  ) => {
    const { id } = await store.create({ kind: "blank" })
    const work = store.work(id)
    await vi.waitFor(() => expect(work.get().status).toBe("ready"), TIMEOUT)
    work.change({
      message: typeof message === "string" ? bytesOf(message) : message,
      target: { scheme: "http", host: "127.0.0.1", port: server.port },
      reuses_connection: false,
      ...more,
    })
    await work.flush()
    expect(work.get().save).toEqual({ status: "saved" })
    return { id, work }
  }

  const get = (path: string) => `GET ${path} HTTP/1.1\r\n\r\n`

  /** Says yes to a question. */
  const onAsked = (id: ApprovalId) => {
    const { question, answer } = createApprovalSource(client, project)
    void question(id, "once").then(({ fingerprint }) =>
      answer(id, { choice: "once", fingerprint })
    )
  }

  const allow = async (include: string[]) => {
    await client.call("scope.set", { include }, { project, onAsked })
  }

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "rawbyte-"))
    server = await startServer()
    running = await startEngine({ folder, count: 2 })
    if (running.project === null) throw new Error("no project")
    project = running.project
    client = new Client(running.bridge)
    await untilReady(client)
    await client.call("project.open", { id: project })
    source = engineReplay(
      client,
      project,
      createApprovalSource(client, project)
    )
    store = new ReplayStore(source)
    store.start()
    await ready()
  }, 60_000)

  afterAll(async () => {
    store.dispose()
    // It stores what is open on its way out, and that has to arrive before the engine ends.
    await source.load(signal)
    await running.stop()
    await server.stop()
    await rm(folder, { recursive: true, force: true })
  }, 60_000)

  it("names the limits that the engine has", async () => {
    const { data } = await client.call("replay.list", {}, { project })
    const { group, ...limits } = data.limits
    expect(source.limits).toEqual({ ...limits, conversations: [] })
    expect(group).toBeGreaterThan(1)
  })

  it("sends nothing outside the scope", async () => {
    const { work } = await open(get("/outside"))
    await vi.waitFor(() => expect(work.get().check.value).not.toBeNull())
    expect(work.get().check.value?.decision.verdict).toBe("blocked")
    await work.send()
    expect(work.get().refusal?.kind).toBe("scope")
    expect(work.get().versions).toEqual([])

    // The screen asks again by itself, or Send would stay off.
    await allow(["127.0.0.1"])
    await vi.waitFor(
      () => expect(work.get().check.value?.decision.verdict).toBe("allowed"),
      TIMEOUT
    )
    const hidden = "GET / HTTP/1.1\r\nHost: other.example\r\n\r\n"
    work.change({ message: bytesOf(hidden) })
    await work.send()
    expect(work.get().refusal?.kind).toBe("scope")
    expect(server.received).toEqual([])
  })

  it("sends the bytes on the screen and keeps them with the answer", async () => {
    const exact = Uint8Array.of(
      ...bytesOf("POST /raw HTTP/1.1\r\nContent-Length: 4\r\nX:{{a}}\r\n\r\n"),
      0,
      255,
      10,
      13
    )
    const { work } = await open(exact, { is_raw: true })
    await work.send()
    expect(work.get().refusal).toBeNull()
    expect(server.received.at(-1)).toEqual(Buffer.from(exact))
    const [version] = work.get().versions
    expect(version).toMatchObject({
      number: 1,
      outcome: "answered",
      sent: { at_least: exact.length, total: exact.length },
      hops: [{ status: 200, size: 5 }],
    })
    expect(work.get().base).toBe(version?.id)
    const exchange = version?.hops[0]?.exchange
    if (!version || !exchange) throw new Error("no exchange")
    const traffic = createTrafficSource(client, project)
    const { rows } = await traffic.search(
      { query: "", sort: null, cursor: null, skip: 0, limit: 500 },
      signal
    )
    const row = rows.find(({ id }) => id === exchange)
    expect(row?.context.source).toBe("replay")
    const body = {
      side: "request",
      decoded: false,
      offset: 0,
      length: 9,
    } as const
    const stored = await traffic.read(exchange, body, signal)
    expect(readBytes(stored.content.untrusted_content)).toEqual(
      Uint8Array.of(0, 255, 10, 13)
    )

    // The draft was stored after the send as well, and what was written is still there.
    await work.flush()
    expect(work.get().save).toEqual({ status: "saved" })
    const written = await source.readVersion(version.id, signal)
    expect(written.message).toEqual(exact)
  })

  it("keeps an answer that wants to do harm as data", async () => {
    const { work } = await open(get("/hostile"))
    await work.send()
    const [version] = work.get().versions
    expect(version).toMatchObject({ outcome: "answered", hops: [{ size: 4 }] })
    const away = await open(get("/away"), {
      redirects: { follow: true, most: 5 },
    })
    await away.work.send()
    const hops = away.work.get().versions[0]?.hops
    expect(hops).toHaveLength(2)
    expect(hops?.[1]).toMatchObject({ exchange: null, status: null })
    expect(hops?.[1]?.blocked).toBeTruthy()
  })

  it("keeps a failure as a version", async () => {
    const { work } = await open(get("/drop"))
    await work.send()
    const [version] = work.get().versions
    expect(version?.outcome).toBe("failed")
    expect(version?.reason).toBeTruthy()
    expect(version?.sent.at_most).toBe(version?.sent.total)
  })

  it.each(["/hang", "/half"])("cancels %s and says what left", async (path) => {
    const { work } = await open(get(path))
    const before = server.received.length
    const done = work.send()
    await vi.waitFor(
      () => expect(server.received[before]?.includes("\r\n\r\n")).toBe(true),
      TIMEOUT
    )
    work.cancel()
    await done
    expect(work.get()).toMatchObject({ run: null, refusal: null })
    const [version] = work.get().versions
    expect(version?.outcome).toBe("cancelled")
    expect(version?.sent.at_least).toBe(version?.sent.total)
  })

  it("sends nothing when it is cancelled at once", async () => {
    const { work } = await open(get("/never"))
    const before = server.received.length
    const done = work.send()
    work.cancel()
    await done
    expect(work.get().refusal?.kind).toBe("declined")
    expect(work.get().versions).toEqual([])
    expect(server.received).toHaveLength(before)
  })

  it("ends at Stop, and sends nothing until traffic goes on", async () => {
    const { work } = await open(get("/hang"))
    const before = server.received.length
    const done = work.send()
    await vi.waitFor(
      () => expect(server.received[before]?.includes("\r\n\r\n")).toBe(true),
      TIMEOUT
    )
    await client.call("traffic.stop", {})
    await done
    expect(work.get().versions[0]?.outcome).toBe("failed")
    await work.send()
    expect(work.get().refusal?.kind).toBe("failed")
    expect(work.get().versions).toHaveLength(1)
    expect(server.received).toHaveLength(before + 1)
    await client.call("traffic.resume", {}, { project, onAsked })
  })

  it("stores any bytes as a draft and refuses what is no request", async () => {
    const junk = Uint8Array.from({ length: 5000 }, (_, at) => (at * 97) % 256)
    const { work } = await open(junk, { is_raw: true })
    const before = server.received.length
    await work.send()
    expect(work.get().refusal?.kind).toBe("message")
    expect(server.received).toHaveLength(before)
    const large = new Uint8Array(source.limits.message + 1)
    work.change({ message: large })
    await work.flush()
    expect(work.get().save.status).toBe("failed")
  })

  it("keeps the list, and never overwrites the draft of another window", async () => {
    const page = await createTrafficSource(client, project).search(
      { query: "", sort: null, cursor: null, skip: 0, limit: 500 },
      signal
    )
    const captured = page.rows.find(
      ({ context }) => context.source === "browser"
    )
    if (!captured) throw new Error("no captured exchange")
    await store.createFrom([captured.id])
    const active = store.get().active
    if (active?.kind !== "tab") throw new Error("nothing is open")
    const { id } = active
    const { host } = captured.traffic.untrusted_content
    expect(store.get().tabs.at(-1)).toMatchObject({ id, method: "GET", host })

    const group = await store.createGroup("Orders", "red")
    await store.moveTab(id, group.id, null)
    await store.changeTab(id, { name: "One", color: "blue" })
    await store.changeTab(id, { name: null })
    await store.close(id)
    expect(store.get().tabs.some((tab) => tab.id === id)).toBe(false)
    await store.reopen(id)

    await vi.waitFor(
      async () => expect((await source.load(signal)).active).toBe(id),
      TIMEOUT
    )
    const other = new ReplayStore(
      engineReplay(client, project, source.approvals)
    )
    other.start()
    await vi.waitFor(() => expect(other.get().status).toBe("ready"), TIMEOUT)
    expect(other.get().tabs).toEqual(store.get().tabs)
    expect(other.get().groups).toEqual([group])
    expect(other.get().active).toEqual({ kind: "tab", id })
    expect(other.get().tabs.find((tab) => tab.id === id)).toMatchObject({
      name: null,
      color: "blue",
      group: group.id,
    })

    const [mine, theirs] = [store.work(id), other.work(id)]
    for (const work of [mine, theirs]) {
      await vi.waitFor(() => expect(work.get().status).toBe("ready"), TIMEOUT)
    }
    theirs.change({ message: bytesOf(get("/theirs")) })
    await theirs.flush()
    mine.change({ message: bytesOf(get("/mine")) })
    await mine.flush()
    expect(mine.get().save).toMatchObject({ isConflict: true })
    await mine.settle("other")
    expect(textOf(mine.get().draft?.message ?? new Uint8Array())).toBe(
      get("/theirs")
    )

    // A version that another window made appears here.
    const target = {
      scheme: "http",
      host: "127.0.0.1",
      port: server.port,
    } as const
    theirs.change({ target })
    await theirs.send()
    await vi.waitFor(
      () => expect(mine.get().versions).toEqual(theirs.get().versions),
      TIMEOUT
    )
    expect(mine.get().versions).toHaveLength(1)
    other.dispose()
  })

  it("counts a group before it sends it, in each order", async () => {
    const group = await store.createGroup("All", null)
    const ids: TabId[] = []
    for (const number of [1, 2, 3]) {
      const { id } = await open(get(`/group/${number}`))
      await store.moveTab(id, group.id, null)
      ids.push(id)
    }
    store.openGroup(group.id)
    const plan = () => store.get().plans.get(group.id)
    for (const [order, connections] of [
      ["sequence", 3],
      ["parallel", 3],
      ["one_connection", 1],
    ] as const) {
      const before = server.received.length
      store.planGroup(group.id, { order })
      await vi.waitFor(() => expect(plan()?.check?.requests).toBe(3), TIMEOUT)
      expect(server.received).toHaveLength(before)
      await store.sendGroup(group.id)
      expect([...(plan()?.results.keys() ?? [])]).toEqual(ids)
      expect(
        [...(plan()?.results.values() ?? [])].map(
          ({ version }) => version?.outcome
        )
      ).toEqual(["answered", "answered", "answered"])
      expect(server.received).toHaveLength(before + connections)
    }
  })

  it("keeps everything when the engine crashes", async () => {
    const { id, work } = await open(get("/before-crash"))
    await work.send()
    const { versions } = work.get()
    expect(versions).toHaveLength(1)
    running.crash()
    await vi.waitFor(async () => {
      await client.call("project.open", { id: project })
      expect(
        (await source.load(signal)).tabs.some((tab) => tab.id === id)
      ).toBe(true)
    }, TIMEOUT)
    const stored = await source.readDraft(id, signal)
    expect(textOf(stored.draft.message)).toBe(get("/before-crash"))
    expect(stored.base).toBe(versions[0]?.id)
    expect((await source.versions(id, null, signal)).versions).toEqual(versions)
  }, 60_000)
})
