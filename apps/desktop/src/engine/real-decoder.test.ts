/** The Decoder against a real engine process. See `testing/real-engine.ts` for how to run it. */
import { mkdtemp, readdir, readFile, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { Client, type ProjectId } from "@rawbyte/protocol"
import { afterAll, beforeAll, describe, expect, it } from "vitest"

import { engineDecoder } from "@/decoder/engine-source"
import type { ChainStore, DecoderSource } from "@/decoder/source"
import { bytesOf, textOf } from "@/traffic/format/bytes"

import { hasEngine, startEngine, untilReady } from "./testing/real-engine"

const KEY = "0123456789abcdef".repeat(2)

describe.skipIf(!hasEngine)("the Decoder with a real engine", () => {
  const { signal } = new AbortController()
  let folder: string
  let running: Awaited<ReturnType<typeof startEngine>>
  let project: ProjectId
  let client: Client
  let source: DecoderSource
  let chains: ChainStore

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "rawbyte-"))
    running = await startEngine({ folder, count: 1 })
    if (running.project === null) throw new Error("no project")
    project = running.project
    client = new Client(running.bridge)
    await untilReady(client)
    await client.call("project.open", { id: project })
    source = engineDecoder(client, project)
    if (source.chains === null) throw new Error("no chains")
    chains = source.chains
  }, 60_000)

  afterAll(async () => {
    await rm(folder, { recursive: true, force: true })
  }, 60_000)

  it("names the limits that the engine has", async () => {
    const { data } = await client.call("transform.list", {})
    expect(data).toMatchObject({
      keys: source.acceptsKeys,
      max_input: source.maxInput,
      max_steps: source.maxSteps,
    })
    const transforms = await source.list(signal)
    const guesses = transforms.filter((transform) => transform.is_guess)
    expect(guesses.map(({ name }) => name)).toContain("protobuf_decode")
    const encode = transforms.find(({ name }) => name === "base64_encode")
    expect(encode?.params[0]?.default).toBe(true)
  })

  it("runs the largest input and reads all of a middle step", async () => {
    const input = Uint8Array.from(
      { length: source.maxInput },
      (_, at) => (at * 31) % 256
    )
    const steps = [
      { transform: "base64_encode", params: {} },
      { transform: "base64_decode", params: {} },
      { transform: "sha256", params: {} },
    ]
    const request = { input, steps, keys: [] }
    const result = await source.run(request, signal)
    expect(result.failure).toBeNull()
    expect(result.steps[1]).toMatchObject({ size: input.length, isCut: true })
    const middle = { ...request, steps: steps.slice(0, 2) }
    const read = await source.read(middle, 0, input.length, signal)
    expect(Buffer.compare(read, input)).toBe(0)

    const larger = { ...request, input: new Uint8Array(input.length + 1) }
    await expect(source.run(larger, signal)).rejects.toThrow("larger than")
  }, 60_000)

  it("says which step failed", async () => {
    const request = {
      input: bytesOf("a"),
      steps: [
        { transform: "url_encode", params: {} },
        { transform: "base64_decode", params: {} },
      ],
      keys: [],
    }
    const { steps, failure } = await source.run(request, signal)
    expect(steps).toHaveLength(1)
    expect(failure).toMatchObject({ step: 1, transform: "base64_decode" })
  })

  it("stops a run", async () => {
    const stopping = new AbortController()
    const request = {
      input: new Uint8Array(1_000_000),
      steps: [{ transform: "hex_encode", params: {} }],
      keys: [],
    }
    const run = source.run(request, stopping.signal)
    stopping.abort(new Error("stopped"))
    await expect(run).rejects.toThrow("stopped")
    const { data } = await client.call("engine.status", {})
    expect(data).toBeDefined()
  })

  it("keeps the versions of a chain", async () => {
    const step = (transform: string, on = true) => ({
      transform,
      params: {},
      on,
    })
    const first = await chains.save({
      id: null,
      name: "Token",
      after: null,
      steps: [step("base64_encode"), step("hex_encode", false)],
    })
    const next = { ...first, after: 1, name: "Token", steps: [step("sha256")] }
    expect(await chains.save(next)).toEqual({ id: first.id, version: 2 })
    await expect(chains.save(next)).rejects.toThrow()
    const kept = await chains.get(first.id, 1, signal)
    expect(kept.steps.map(({ on }) => on)).toEqual([true, false])
    expect(kept.steps[0]?.params).toEqual({ padding: true })
    expect(await chains.versions(first.id, signal)).toHaveLength(2)
    expect(await chains.list(signal)).toMatchObject([
      { name: "Token", version: 2, steps: 1 },
    ])
  })

  it("uses a key and leaves it on no disk", async () => {
    const request = {
      input: bytesOf("message"),
      steps: [{ transform: "hmac_sha256", params: {} }],
      keys: [{ step: 0, name: "key", value: KEY }],
    }
    const { steps } = await source.run(request, signal)
    expect(textOf(steps[0]?.bytes ?? new Uint8Array())).toMatch(
      /^[0-9a-f]{64}$/
    )
    const read = await source.read(request, 0, 64, signal)
    expect(read).toEqual(steps[0]?.bytes)
    await running.stop()

    const entries = await readdir(folder, {
      recursive: true,
      withFileTypes: true,
    })
    const files = entries.filter((entry) => entry.isFile())
    let hasRecord = false
    for (const file of files) {
      const bytes = await readFile(join(file.parentPath, file.name))
      hasRecord ||= bytes.includes("transform.run")
      expect(bytes.includes(KEY), file.name).toBe(false)
    }
    expect(hasRecord).toBe(true)
  })
})
